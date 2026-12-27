//! One Rust shard behind wire protocol v0 (include/snc/wire.h): EXEC, CREATE, DELETE, TOPOLOGY, CLUSTER,
//! started with snc_server's command line (flags.rs) and answering part of its admin port (admin.rs).
//! One pinned thread reads, executes, commits and answers (conn.rs).

use std::io::{self, Write};
use std::net::TcpListener;
use std::process::exit;
use std::thread;
use std::time::{Duration, Instant};

use snc_core::conn::{ConnId, Conns, HEADER, Waker};
use snc_core::lease::Leases;
use snc_core::{
    Config, Durability, ExecOptions, ObjectId, OpenError, Pending, Shard, Status, allowed_cpus, block_stop_signals,
    pin_to_cpu, recover, wait_stop_signal,
};

#[path = "snc_rs_server/admin.rs"]
mod admin;
#[path = "snc_rs_server/flags.rs"]
mod flags;

const SLOTS: usize = 4096;
const MAP_EPOCH: u32 = 1;
const IDLE_SPIN: Duration = Duration::from_micros(50);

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

fn main() {
    let flags = flags::parse(std::env::args_os().skip(1));
    let (host, port, dir) = (flags.host, flags.port, &flags.data_dir);
    say(format_args!("snc_server: listening on {host}, loopback only (--host)"));
    // Before any thread starts, so each inherits it.
    block_stop_signals();
    if flags.space_uuid && matches!(recover(dir), Err(OpenError::NotInitialized)) {
        eprintln!(
            "snc_server: not started: a new primary's space UUID is generated, or comes from the --control \
             placement map, never supplied (N1): start it without one, then start its standby with the UUID it reports"
        );
        exit(1);
    }
    let leases = Leases::from_witnesses(flags.lease_authority, flags.leases);
    let waker = Waker::new().unwrap_or_else(|e| die("eventfd", e));
    let synced = waker.clone();
    let cfg = Config { allow_unchecked: flags.placement_unchecked, ..Config::default() };
    let shard = Shard::start(dir, &leases, &cfg, Box::new(move || synced.wake())).unwrap_or_else(|e| die("open", e));
    let listener = TcpListener::bind((host, port)).unwrap_or_else(|e| die("bind", e));
    eprintln!(
        "snc_rs_server: port {port} objects {} durable_lsn {} torn_tails {} direct_io {}",
        shard.objects().count(),
        shard.durable_lsn(),
        shard.torn_tails(),
        shard.direct_io()
    );
    let uuid: String = shard.space_uuid().iter().map(|b| format!("{b:02x}")).collect();
    say(format_args!(
        "snc_server shards=1 ports {port}-{port} durability=DURABLE (WAL, fdatasync) mint_local={}\nspace uuid {uuid}",
        u8::from(flags.mint_local)
    ));
    let conns = Conns::new(listener, waker).unwrap_or_else(|e| die("epoll", e));
    if flags.admin_port != 0 {
        let at = flags.admin_port as u16;
        let listener = TcpListener::bind((host, at)).unwrap_or_else(|e| {
            eprintln!("cannot listen on admin port {host}:{at}: {e}");
            exit(1)
        });
        admin::start(listener, uuid, shard.lease_block());
    }
    thread::spawn(|| {
        wait_stop_signal();
        exit(0)
    });
    // Last, so the threads started above stay off the shard's CPU.
    pin(&flags.cpus);
    if let Err(e) = run(shard, conns, flags.group_commit, flags.spin) {
        die("epoll", e);
    }
}

/// println! panics once the reader of stdout is gone.
fn say(line: std::fmt::Arguments) {
    let _ = writeln!(io::stdout(), "{line}");
}

fn die(what: &str, e: impl std::fmt::Debug) -> ! {
    eprintln!("snc_rs_server: {what}: {e:?}");
    exit(1)
}

/// The first shard's CPU: the first of --cpus, or of those this process may use. Not being able to pin is no error.
fn pin(cpus: &[i64]) {
    let cpu = cpus.first().and_then(|&c| usize::try_from(c).ok());
    if let Some(cpu) = cpu.or_else(|| allowed_cpus().ok()?.first().copied()) {
        let _ = pin_to_cpu(cpu);
    }
}

/// Runs what the clients sent and answers what is durable; the WAL is synced on its own thread meanwhile. Idle, it
/// polls for `IDLE_SPIN` before it sleeps.
fn run(mut shard: Shard, mut conns: Conns, group: Duration, spin: bool) -> io::Result<()> {
    // Answers waiting for the WAL: at most those of the flush in flight and of the next.
    let mut waiting: Vec<(ConnId, u64, Pending)> = Vec::new();
    let mut idle: Option<Instant> = None;
    let mut answered = shard.durable_lsn();
    loop {
        let sleep = !spin && !shard.gathering() && idle.is_some_and(|t| t.elapsed() >= IDLE_SPIN);
        let wait = if sleep { None } else { Some(Duration::ZERO) };
        let handle = |c: ConnId, f: &[u8], shard: &mut Shard, waiting: &mut Vec<_>| match handle(shard, f) {
            Answer::Now(reply) => Some(reply),
            Answer::Later(req_id, p) => {
                shard.ready(p).map_err(|p| waiting.push((c, req_id, p))).ok().map(|r| resp(req_id, &r))
            }
        };
        if conns.poll(wait, |c, f| handle(c, f, &mut shard, &mut waiting))? {
            idle = None;
        } else {
            idle.get_or_insert_with(Instant::now);
            std::hint::spin_loop();
        }
        shard.poll_commit(group);
        if shard.durable_lsn() != answered {
            answered = shard.durable_lsn();
            for (c, req_id, p) in std::mem::take(&mut waiting) {
                match shard.ready(p) {
                    Ok(r) => conns.respond(c, &resp(req_id, &r)),
                    Err(p) => waiting.push((c, req_id, p)),
                }
            }
        }
        conns.flush(|c, f| handle(c, f, &mut shard, &mut waiting));
    }
}

enum Answer {
    Now(Vec<u8>),
    Later(u64, Pending),
}

fn u32_at(f: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(f[at..at + 4].try_into().unwrap())
}

fn u64_at(f: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(f[at..at + 8].try_into().unwrap())
}

fn handle(shard: &mut Shard, f: &[u8]) -> Answer {
    let (kind, flags, op, req_id) = (f[4], f[5], u32_at(f, 8), u64_at(f, 16));
    let target = ObjectId::from_bytes(&f[24..40]);
    let args = &f[HEADER..];
    let opts = ExecOptions {
        expected_version: u64_at(f, 40),
        durability: if flags & APPLIED != 0 { Durability::Applied } else { Durability::Durable },
        allow_undurable: flags & ALLOW_UNDURABLE != 0,
    };
    let now = |status: Status, body: Vec<u8>| {
        let mut h = header(req_id, status, 0, ObjectId::NULL, 0, 0, body.len());
        h.extend_from_slice(&body);
        Answer::Now(h)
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
    Answer::Later(req_id, p)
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
