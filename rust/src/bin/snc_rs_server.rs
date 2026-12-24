//! One Rust shard behind wire protocol v0 (include/snc/wire.h): EXEC, CREATE, DELETE, TOPOLOGY, CLUSTER.
//! Readers parse frames on their own threads; the shard thread executes a batch, commits once, then answers.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::exit;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;

use snc_core::{DEFAULT_SEGMENT_BYTES, Durability, ExecOptions, ObjectId, Shard, Status, init_with};

const HEADER: usize = 48;
const MAX_FRAME: usize = HEADER + (64 << 10);
const SLOTS: usize = 4096;
const MAP_EPOCH: u32 = 1;
const BATCH: usize = 4096;

const EXEC: u8 = 1;
const CREATE: u8 = 2;
const DELETE: u8 = 3;
const TOPOLOGY: u8 = 4;
const CLUSTER: u8 = 5;
const RESP: u8 = 16;
const ALLOW_UNDURABLE: u8 = 1;
const APPLIED: u8 = 2;
const SEQUENCED: u8 = 4;
const DURABLE: u8 = 1;

enum Msg {
    Open(u64, TcpStream),
    Req(u64, Vec<u8>),
    Closed(u64),
}

fn main() {
    let mut port = 7000u16;
    let mut host = "127.0.0.1".to_string();
    let mut dir = None;
    let mut unchecked = false;
    let mut args = std::env::args().skip(1);
    while let Some(k) = args.next() {
        let v = args.next().unwrap_or_else(|| usage());
        match k.as_str() {
            "--port" => port = v.parse().unwrap_or_else(|_| usage()),
            "--host" => host = v,
            "--data-dir" => dir = Some(PathBuf::from(v)),
            "--sb-placement" if v == "unchecked" => unchecked = true,
            _ => usage(),
        }
    }
    let dir = dir.unwrap_or_else(|| usage());
    // No authentication here, so loopback only (docs/PORT_AUTHENTICATION_DESIGN.md 5.7).
    if !host.parse::<std::net::Ipv4Addr>().is_ok_and(|a| a.is_loopback()) {
        eprintln!("snc_rs_server: --host {host} is not loopback, and this server does not authenticate peers");
        exit(2);
    }
    if std::fs::read_dir(&dir).map_or(true, |mut d| d.next().is_none()) {
        init_with(&dir, unchecked).unwrap_or_else(|e| die("init", e));
    }
    let shard = Shard::open_checked(&dir, DEFAULT_SEGMENT_BYTES, unchecked).unwrap_or_else(|e| die("open", e));
    let listener = TcpListener::bind((host.as_str(), port)).unwrap_or_else(|e| die("bind", e));
    eprintln!(
        "snc_rs_server: port {port} objects {} durable_lsn {} torn_tails {} direct_io {}",
        shard.objects().count(),
        shard.durable_lsn(),
        shard.torn_tails(),
        shard.direct_io()
    );
    let (tx, rx) = sync_channel(1 << 16);
    thread::spawn(move || accept(listener, tx));
    run(shard, rx);
}

fn usage() -> ! {
    eprintln!("usage: snc_rs_server --data-dir DIR [--port P] [--host H] [--sb-placement unchecked]");
    exit(2)
}

fn die(what: &str, e: impl std::fmt::Debug) -> ! {
    eprintln!("snc_rs_server: {what}: {e:?}");
    exit(1)
}

fn accept(listener: TcpListener, tx: SyncSender<Msg>) {
    for (conn, s) in (0u64..).zip(listener.incoming()) {
        let Ok(s) = s else { continue };
        let _ = s.set_nodelay(true);
        let Ok(w) = s.try_clone() else { continue };
        if tx.send(Msg::Open(conn, w)).is_err() {
            return;
        }
        let tx = tx.clone();
        thread::spawn(move || {
            let _ = read_frames(conn, s, &tx);
            let _ = tx.send(Msg::Closed(conn));
        });
    }
}

fn read_frames(conn: u64, s: TcpStream, tx: &SyncSender<Msg>) -> io::Result<()> {
    let mut r = io::BufReader::with_capacity(1 << 16, s);
    loop {
        let mut len = [0u8; 4];
        r.read_exact(&mut len)?;
        let len = u32::from_le_bytes(len) as usize;
        if !(HEADER..=MAX_FRAME).contains(&len) {
            return Ok(());
        }
        let mut f = vec![0u8; len];
        f[..4].copy_from_slice(&(len as u32).to_le_bytes());
        r.read_exact(&mut f[4..])?;
        if tx.send(Msg::Req(conn, f)).is_err() {
            return Ok(());
        }
    }
}

fn run(mut shard: Shard, rx: Receiver<Msg>) {
    let mut conns: HashMap<u64, (TcpStream, Vec<u8>)> = HashMap::new();
    let mut pending = Vec::new();
    let mut closed = Vec::new();
    while let Ok(first) = rx.recv() {
        let mut next = Some(first);
        let mut n = 0;
        while let Some(m) = next {
            match m {
                Msg::Open(c, s) => {
                    conns.insert(c, (s, Vec::new()));
                }
                Msg::Closed(c) => closed.push(c),
                Msg::Req(c, f) => pending.push((c, handle(&mut shard, &f))),
            }
            n += 1;
            next = if n < BATCH { rx.try_recv().ok() } else { None };
        }
        shard.commit();
        for (c, (h, body)) in pending.drain(..) {
            let reply = match h {
                Answer::Now(h) => h,
                Answer::Later(req_id, p) => resp(req_id, &shard.wait(p)),
            };
            if let Some((_, out)) = conns.get_mut(&c) {
                out.extend_from_slice(&reply);
                out.extend_from_slice(&body);
            }
        }
        conns.retain(|_, (s, out)| {
            let ok = out.is_empty() || s.write_all(out).is_ok();
            out.clear();
            if !ok {
                let _ = s.shutdown(Shutdown::Both);
            }
            ok
        });
        for c in closed.drain(..) {
            conns.remove(&c);
        }
    }
}

enum Answer {
    Now(Vec<u8>),
    Later(u64, snc_core::Pending),
}

fn u32_at(f: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(f[at..at + 4].try_into().unwrap())
}

fn u64_at(f: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(f[at..at + 8].try_into().unwrap())
}

fn handle(shard: &mut Shard, f: &[u8]) -> (Answer, Vec<u8>) {
    let (kind, flags, op, req_id) = (f[4], f[5], u32_at(f, 8), u64_at(f, 16));
    let target = ObjectId::from_bytes(&f[24..40]);
    let args = &f[HEADER..];
    let opts = ExecOptions {
        expected_version: u64_at(f, 40),
        durability: if flags & APPLIED != 0 { Durability::Applied } else { Durability::Durable },
        allow_undurable: flags & ALLOW_UNDURABLE != 0,
    };
    let now = |status: Status, body: Vec<u8>| {
        (Answer::Now(header(req_id, status, 0, ObjectId::NULL, 0, 0, body.len())), body)
    };
    if flags & SEQUENCED != 0 {
        return now(Status::BadArgs, Vec::new());
    }
    let p = match kind {
        TOPOLOGY => {
            let mut b = vec![0u8; 8 + 2 * SLOTS];
            b[..4].copy_from_slice(&MAP_EPOCH.to_le_bytes());
            b[4..6].copy_from_slice(&1u16.to_le_bytes());
            return now(Status::Ok, b);
        }
        CLUSTER => return now(Status::Ok, vec![0u8; 24 + SLOTS]),
        EXEC => shard.execute(target, op, args, opts),
        CREATE => shard.create(op, args),
        DELETE => shard.delete(target, opts),
        _ => return now(Status::BadArgs, Vec::new()),
    };
    (Answer::Later(req_id, p), Vec::new())
}

fn resp(req_id: u64, r: &snc_core::Reply) -> Vec<u8> {
    let flags = if r.durable { DURABLE } else { 0 };
    let mut h = header(req_id, r.status, r.app_code, r.id, r.version, flags, r.result.len());
    h.extend_from_slice(&r.result);
    h
}

fn header(req_id: u64, status: Status, app_code: u16, id: ObjectId, version: u64, flags: u8, body: usize) -> Vec<u8> {
    let mut h = Vec::with_capacity(HEADER + body);
    h.extend_from_slice(&((HEADER + body) as u32).to_le_bytes());
    h.extend_from_slice(&[RESP, flags]);
    h.extend_from_slice(&(status as u16).to_le_bytes());
    h.extend_from_slice(&app_code.to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes());
    h.extend_from_slice(&MAP_EPOCH.to_le_bytes());
    h.extend_from_slice(&req_id.to_le_bytes());
    h.extend_from_slice(&id.to_bytes());
    h.extend_from_slice(&version.to_le_bytes());
    h
}
