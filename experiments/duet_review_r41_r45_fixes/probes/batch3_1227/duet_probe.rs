//! Duet adversarial probes for PRs 747 and 749 (not part of the PRs). Run with --test-threads=1 --nocapture.
//! SNC_SHIM: path of slowio.so (LD_PRELOAD); probes that need it are skipped without it.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use snc_core::account::{self, OP_DEPOSIT, OP_GET_BALANCE, TYPE_ID};
use snc_core::testdir::{TestDir, free_ports, lease_flags};
use snc_core::ObjectId;

struct Server(Child, u16);

impl Server {
    fn start(dir: &TestDir, env: &[(&str, String)]) -> Server {
        let port = free_ports(1);
        let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"));
        c.args(["--shards", "1", "--port", &port.to_string(), "--data-dir"])
            .arg(dir.path().join("data"))
            .args(lease_flags())
            .stderr(Stdio::null());
        for (k, v) in env {
            c.env(k, v);
        }
        let child = c.spawn().unwrap();
        let s = Server(child, port);
        for _ in 0..400 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return s;
            }
            sleep(Duration::from_millis(25));
        }
        panic!("server did not start");
    }

    fn connect(&self) -> TcpStream {
        let s = TcpStream::connect(("127.0.0.1", self.1)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        s
    }

    fn rss_kb(&self) -> u64 {
        let st = std::fs::read_to_string(format!("/proc/{}/status", self.0.id())).unwrap_or_default();
        st.lines().find_map(|l| l.strip_prefix("VmRSS:")).map_or(0, |v| v.trim().trim_end_matches(" kB").parse().unwrap())
    }

    fn alive(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn frame(kind: u8, flags: u8, op: u32, req_id: u64, target: ObjectId, expected: u64, args: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    f.extend_from_slice(&((48 + args.len()) as u32).to_le_bytes());
    f.extend_from_slice(&[kind, flags, 0, 0]);
    f.extend_from_slice(&op.to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes());
    f.extend_from_slice(&req_id.to_le_bytes());
    f.extend_from_slice(&target.to_bytes());
    f.extend_from_slice(&expected.to_le_bytes());
    f.extend_from_slice(args);
    f
}

#[derive(Debug)]
struct Resp {
    flags: u8,
    status: u16,
    req_id: u64,
    id: ObjectId,
    version: u64,
    body: Vec<u8>,
}

fn read_resp(s: &mut TcpStream) -> std::io::Result<Resp> {
    let mut h = [0u8; 48];
    s.read_exact(&mut h)?;
    let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    let mut body = vec![0u8; len - 48];
    s.read_exact(&mut body)?;
    let u64_at = |i: usize| u64::from_le_bytes(h[i..i + 8].try_into().unwrap());
    Ok(Resp {
        flags: h[5],
        status: u16::from_le_bytes(h[6..8].try_into().unwrap()),
        req_id: u64_at(16),
        id: ObjectId::from_bytes(&h[24..40]),
        version: u64_at(40),
        body,
    })
}

fn call(s: &mut TcpStream, f: Vec<u8>) -> Resp {
    s.write_all(&f).unwrap();
    read_resp(s).unwrap()
}

fn create(s: &mut TcpStream) -> ObjectId {
    let r = call(s, frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(1, 1, b"a@b", b"n")));
    assert_eq!(r.status, 0, "create answered {r:?}");
    r.id
}

fn deposit(id: ObjectId, req: u64) -> Vec<u8> {
    frame(1, 0, OP_DEPOSIT, req, id, 0, &account::amount_args(1, 0))
}

fn get_balance(id: ObjectId, req: u64) -> Vec<u8> {
    frame(1, 0, OP_GET_BALANCE, req, id, 0, &[])
}

fn shim() -> Option<String> {
    std::env::var("SNC_SHIM").ok()
}

/// A client that pipelines writes and map requests and never reads; another client's durable writes are not delayed.
#[test]
fn p1_staller_with_writes_delays_no_writer() {
    let dir = TestDir::new("p1");
    let srv = Server::start(&dir, &[]);
    let mut good = srv.connect();
    let id = create(&mut good);
    let mut slow = srv.connect();
    slow.set_write_timeout(Some(Duration::from_millis(300))).unwrap();
    let mut ask = Vec::new();
    for i in 0..4096u64 {
        ask.extend(frame(4, 0, 0, i, ObjectId::NULL, 0, &[]));
        ask.extend(deposit(id, i));
    }
    let mut sent = 0usize;
    while let Ok(()) = slow.write_all(&ask) {
        sent += 1;
        if sent > 200 {
            break;
        }
    }
    let mut worst = Duration::ZERO;
    for i in 0..200 {
        let t = Instant::now();
        let r = call(&mut good, deposit(id, 1_000_000 + i));
        worst = worst.max(t.elapsed());
        assert_eq!((r.status, r.flags & 1), (0, 1));
    }
    println!("p1: staller wrote {sent} rounds; worst durable deposit of good client {worst:?}");
    assert!(worst < Duration::from_millis(500));
}

/// 1000 idle connections, 50 half-frames that never finish, 20 that reset with answers owed, one staller: a client
/// is still served promptly.
#[test]
fn p2_idle_half_open_and_reset_clients() {
    let dir = TestDir::new("p2");
    let srv = Server::start(&dir, &[]);
    let mut good = srv.connect();
    let id = create(&mut good);
    let idle: Vec<TcpStream> = (0..1000).map(|_| srv.connect()).collect();
    let half: Vec<TcpStream> = (0..50)
        .map(|_| {
            let mut s = srv.connect();
            let f = deposit(id, 5);
            s.write_all(&f[..30]).unwrap();
            s
        })
        .collect();
    for _ in 0..20 {
        let s = srv.connect();
        let mut s2 = s.try_clone().unwrap();
        let mut f = Vec::new();
        for i in 0..2000 {
            f.extend(deposit(id, i));
        }
        s2.write_all(&f).unwrap();
        // RST with answers owed: SO_LINGER 0 is not in std; shut both sides instead.
        let _ = s.shutdown(Shutdown::Both);
    }
    let mut worst = Duration::ZERO;
    for i in 0..100 {
        let t = Instant::now();
        let r = call(&mut good, deposit(id, 9_000_000 + i));
        worst = worst.max(t.elapsed());
        assert_eq!(r.status, 0);
    }
    let r = call(&mut good, get_balance(id, 1));
    println!("p2: worst {worst:?}; balance body {:?}", &r.body[..8.min(r.body.len())]);
    drop((idle, half));
    assert!(worst < Duration::from_millis(500));
}

/// Slow sync (shim): while one client's flush is in flight, another client's reads of a durable object are answered.
#[test]
fn p3_reads_go_on_while_a_slow_sync_runs() {
    let Some(shim) = shim() else { return println!("p3 skipped: no SNC_SHIM") };
    let dir = TestDir::new("p3");
    let srv = Server::start(&dir, &[("LD_PRELOAD", shim), ("SNC_SLOW_SYNC_MS", "300".into())]);
    let mut b = srv.connect();
    let bid = create(&mut b);
    let mut a = srv.connect();
    let aid = create(&mut a);
    let t0 = Instant::now();
    a.write_all(&deposit(aid, 77)).unwrap();
    sleep(Duration::from_millis(20));
    let mut worst = Duration::ZERO;
    for i in 0..50 {
        let t = Instant::now();
        let r = call(&mut b, get_balance(bid, i));
        worst = worst.max(t.elapsed());
        assert_eq!(r.status, 0);
    }
    let reads_done = t0.elapsed();
    let r = read_resp(&mut a).unwrap();
    let w = t0.elapsed();
    println!("p3: 50 reads done at {reads_done:?} (worst {worst:?}); deposit answered at {w:?} durable={}", r.flags & 1);
    assert!(w >= Duration::from_millis(290), "a durable answer before its sync ended");
    assert!(worst < Duration::from_millis(100), "reads waited for the sync");
}

/// Slow sync: one client that does read everything pipelines a deposit then many durable reads of the same object.
/// Reports whether the server closed it, how many answers came, and the server's memory.
#[test]
fn p4_pipelined_reads_behind_a_slow_sync() {
    let Some(shim) = shim() else { return println!("p4 skipped: no SNC_SHIM") };
    let dir = TestDir::new("p4");
    let ms = std::env::var("SNC_P4_MS").unwrap_or("300".into());
    let mut srv = Server::start(&dir, &[("LD_PRELOAD", shim), ("SNC_SLOW_SYNC_MS", ms)]);
    let mut s = srv.connect();
    let id = create(&mut s);
    let mut r = s.try_clone().unwrap();
    let got = Arc::new(AtomicU64::new(0));
    let eof = Arc::new(AtomicBool::new(false));
    let (g, e) = (got.clone(), eof.clone());
    let reader = spawn(move || {
        loop {
            match read_resp(&mut r) {
                Ok(_) => {
                    g.fetch_add(1, Ordering::Relaxed);
                }
                Err(_) => {
                    e.store(true, Ordering::Relaxed);
                    return;
                }
            }
        }
    });
    let mut chunk = deposit(id, 0);
    for i in 1..20_000u64 {
        chunk.extend(get_balance(id, i));
    }
    let t = Instant::now();
    let mut sent = 0u64;
    let mut peak = 0;
    while t.elapsed() < Duration::from_secs(3) {
        if s.write_all(&chunk).is_err() {
            break;
        }
        sent += 20_000;
        peak = peak.max(srv.rss_kb());
    }
    sleep(Duration::from_secs(2));
    peak = peak.max(srv.rss_kb());
    let _ = s.shutdown(Shutdown::Write);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !eof.load(Ordering::Relaxed) && got.load(Ordering::Relaxed) < sent && Instant::now() < deadline {
        sleep(Duration::from_millis(50));
    }
    let n = got.load(Ordering::Relaxed);
    println!(
        "p4: sent {sent} requests, got {n} answers, closed early={}, server alive={}, peak RSS {peak} kB",
        eof.load(Ordering::Relaxed) && n < sent,
        srv.alive()
    );
    drop(srv);
    let _ = reader.join();
}

/// kill -9 while a WAL write is held (shim delays pwrite): every version answered durable is recovered.
#[test]
fn p5_kill_during_flush_loses_no_acknowledged_write() {
    let Some(shim) = shim() else { return println!("p5 skipped: no SNC_SHIM") };
    for round in 0..5 {
        let dir = TestDir::new("p5");
        let id;
        let max_acked;
        {
            let mut srv = Server::start(&dir, &[("LD_PRELOAD", shim.clone()), ("SNC_SLOW_PWRITE_MS", "150".into())]);
            let mut s = srv.connect();
            id = create(&mut s);
            let mut r = s.try_clone().unwrap();
            let acked = Arc::new(AtomicU64::new(0));
            let a = acked.clone();
            let reader = spawn(move || {
                while let Ok(x) = read_resp(&mut r) {
                    if x.flags & 1 == 1 && x.status == 0 {
                        a.fetch_max(x.version, Ordering::Relaxed);
                    }
                }
            });
            let mut f = Vec::new();
            for i in 0..200u64 {
                f.extend(deposit(id, i));
            }
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(700 + 60 * round) {
                if s.write_all(&f).is_err() {
                    break;
                }
                sleep(Duration::from_millis(5));
            }
            let _ = srv.0.kill(); // SIGKILL
            let _ = srv.0.wait();
            let _ = reader.join();
            max_acked = acked.load(Ordering::Relaxed);
            std::mem::forget(srv);
        }
        let srv = Server::start(&dir, &[]);
        let mut s = srv.connect();
        let r = call(&mut s, get_balance(id, 1));
        println!("p5 round {round}: max acked version {max_acked}, recovered version {}", r.version);
        assert!(r.version >= max_acked, "acknowledged durable version {max_acked} lost: recovered {}", r.version);
        let _ = r.req_id;
        let _ = r.id;
    }
}

/// Faults build only: SNC_FAULT is set to the point named by SNC_P6_FAULT (e.g. header-write:2, the rollover's
/// segment header). Pipelined durable deposits until the server stops; every version answered durable is recovered.
#[test]
fn p6_failed_rollover_on_the_sync_thread() {
    let Ok(fault) = std::env::var("SNC_P6_FAULT") else { return println!("p6 skipped: no SNC_P6_FAULT") };
    let dir = TestDir::new("p6");
    let id;
    let max_acked;
    let mut sent = 0u64;
    {
        let mut srv = Server::start(&dir, &[("SNC_FAULT", fault.clone())]);
        let mut s = srv.connect();
        id = create(&mut s);
        let mut r = s.try_clone().unwrap();
        let acked = Arc::new(AtomicU64::new(0));
        let a = acked.clone();
        let reader = spawn(move || {
            while let Ok(x) = read_resp(&mut r) {
                if x.flags & 1 == 1 && x.status == 0 {
                    a.fetch_max(x.version, Ordering::Relaxed);
                }
            }
        });
        let mut f = Vec::new();
        for i in 0..1000u64 {
            f.extend(deposit(id, i));
        }
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(60) && srv.alive() {
            if s.write_all(&f).is_err() {
                break;
            }
            sent += 1000;
        }
        let st = srv.0.wait().ok();
        let _ = reader.join();
        max_acked = acked.load(Ordering::Relaxed);
        println!("p6 {fault}: server exit {st:?} after {:?}, {sent} deposits sent", t.elapsed());
    }
    let srv = Server::start(&dir, &[]);
    let mut s = srv.connect();
    let r = call(&mut s, get_balance(id, 1));
    let wal: Vec<_> = std::fs::read_dir(dir.path().join("data")).unwrap().map(|e| e.unwrap().file_name()).collect();
    println!("p6: max acked version {max_acked}, recovered version {} (data dir {wal:?})", r.version);
    assert!(r.version >= max_acked);
}
