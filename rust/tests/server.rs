mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{account_records, log};
use snc_core::account::{self, OP_DEPOSIT, OP_GET_BALANCE, OP_WITHDRAW, TYPE_ID};
use snc_core::testdir::{TestDir, free_ports, lease_flags};
use snc_core::{ObjectId, Status, allowed_cpus, owner};

struct Server(Child, u16);

impl Server {
    fn start(dir: &TestDir) -> Server {
        Server::start_with(dir, "unlimited", &["--shards", "1"])
    }

    /// `fds`: how many descriptors it may have open.
    fn start_with(dir: &TestDir, fds: &str, flags: &[&str]) -> Server {
        let port = free_ports(4);
        std::fs::create_dir_all(dir.path()).unwrap();
        let limit = if fds == "unlimited" { String::new() } else { format!("ulimit -n {fds}; ") };
        let child = Command::new("sh")
            .args(["-c", &format!("{limit}exec \"$0\" \"$@\""), env!("CARGO_BIN_EXE_snc_rs_server")])
            .args(flags)
            .args(["--port", &port.to_string(), "--data-dir"])
            .arg(dir.path().join("data"))
            .args(lease_flags())
            .env("SNC_TRACE", if flags.contains(&"--debug-admin") { "1" } else { "" })
            .stderr(std::fs::File::create(dir.path().join("stderr")).unwrap())
            .spawn()
            .unwrap();
        let s = Server(child, port);
        for _ in 0..200 {
            // The port is open before the directory is, so only an answer says that the server has started.
            if let Ok(mut c) = TcpStream::connect(("127.0.0.1", port)) {
                c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
                call(&mut c, frame(4, 0, 0, 0, ObjectId::NULL, 0, &[]));
                return s;
            }
            sleep(Duration::from_millis(25));
        }
        panic!("server did not start");
    }

    fn connect(&self) -> TcpStream {
        self.connect_to(0)
    }

    fn connect_to(&self, shard: u16) -> TcpStream {
        // `start_with` waited for the first port only.
        let start = Instant::now();
        let s = loop {
            match TcpStream::connect(("127.0.0.1", self.1 + shard)) {
                Err(_) if start.elapsed() < Duration::from_secs(5) => sleep(Duration::from_millis(1)),
                s => break s.unwrap(),
            }
        };
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        s
    }

    /// The share of one CPU it uses over half a second.
    fn busy(&self) -> f64 {
        let ticks = || {
            let stat = std::fs::read_to_string(format!("/proc/{}/stat", self.0.id())).unwrap();
            let f: Vec<&str> = stat.rsplit(')').next().unwrap().split_whitespace().collect();
            f[11].parse::<f64>().unwrap() + f[12].parse::<f64>().unwrap()
        };
        let (t, was) = (Instant::now(), ticks());
        sleep(Duration::from_millis(500));
        (ticks() - was) / 100.0 / t.elapsed().as_secs_f64()
    }

    /// The CPUs a shard thread may run on.
    fn cpus(&self, shard: u16) -> String {
        balance(&mut self.connect_to(shard), ObjectId::NULL); // it answers once it is named and pinned
        let tasks = std::fs::read_dir(format!("/proc/{}/task", self.0.id())).unwrap();
        let of = |name: &str| {
            let t = tasks.map(|t| t.unwrap().path());
            // A start-up thread may be gone by now.
            t.into_iter().find(|t| std::fs::read_to_string(t.join("comm")).is_ok_and(|n| n.trim() == name)).unwrap()
        };
        let status = std::fs::read_to_string(of(&format!("shard-{shard}")).join("status")).unwrap();
        status.lines().find_map(|l| l.strip_prefix("Cpus_allowed_list:")).unwrap().trim().to_string()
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
    app_code: u16,
    req_id: u64,
    id: ObjectId,
    version: u64,
    body: Vec<u8>,
}

fn read_resp(s: &mut TcpStream) -> Resp {
    let mut h = [0u8; 48];
    s.read_exact(&mut h).unwrap();
    let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    assert_eq!(h[4], 16);
    let mut body = vec![0u8; len - 48];
    s.read_exact(&mut body).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes(h[i..i + 2].try_into().unwrap());
    let u64_at = |i: usize| u64::from_le_bytes(h[i..i + 8].try_into().unwrap());
    assert_eq!(u32::from_le_bytes(h[12..16].try_into().unwrap()), 1);
    Resp {
        flags: h[5],
        status: u16_at(6),
        app_code: u16_at(8),
        req_id: u64_at(16),
        id: ObjectId::from_bytes(&h[24..40]),
        version: u64_at(40),
        body,
    }
}

fn call(s: &mut TcpStream, f: Vec<u8>) -> Resp {
    s.write_all(&f).unwrap();
    read_resp(s)
}

fn balance(s: &mut TcpStream, id: ObjectId) -> Option<i64> {
    let r = call(s, frame(1, 0, OP_GET_BALANCE, 0, id, 0, &[]));
    (r.status == Status::Ok as u16).then(|| i64::from_le_bytes(r.body[..8].try_into().unwrap()))
}

fn ask(admin: u16, line: &str) -> String {
    let mut c = TcpStream::connect(("127.0.0.1", admin)).unwrap();
    c.write_all(format!("{line}\n").as_bytes()).unwrap();
    let mut said = String::new();
    c.read_to_string(&mut said).unwrap();
    said
}

#[test]
fn wire_ops_pipelined_and_durable_across_kill() {
    let dir = TestDir::new("server");
    let srv = Server::start(&dir);
    let mut s = srv.connect();

    let t = call(&mut s, frame(4, 0, 0, 7, ObjectId::NULL, 0, &[]));
    assert_eq!((t.status, t.req_id, t.body.len()), (0, 7, 8 + 2 * 4096));
    assert_eq!((&t.body[..4], &t.body[4..6]), (&1u32.to_le_bytes()[..], &1u16.to_le_bytes()[..]));
    assert!(t.body[6..].iter().all(|&b| b == 0));

    let n = 64u64;
    let mut out = Vec::new();
    for i in 0..n {
        out.extend(frame(2, 0, TYPE_ID, i, ObjectId::NULL, 0, &account::create_args(100, i, b"a@b", b"n")));
    }
    s.write_all(&out).unwrap();
    let ids: Vec<ObjectId> = (0..n)
        .map(|i| {
            let r = read_resp(&mut s);
            assert_eq!((r.status, r.req_id, r.version, r.flags & 1), (0, i, 1, 1));
            r.id
        })
        .collect();

    out.clear();
    for (i, id) in ids.iter().enumerate() {
        out.extend(frame(1, 0, OP_DEPOSIT, i as u64, *id, 0, &account::amount_args(i as i64 + 1, 0)));
    }
    s.write_all(&out).unwrap();
    for i in 0..n {
        let r = read_resp(&mut s);
        assert_eq!((r.status, r.req_id, r.id, r.version, r.flags & 1), (0, i, ids[i as usize], 2, 1));
    }

    let r = call(&mut s, frame(1, 0, OP_WITHDRAW, 1, ids[0], 0, &account::amount_args(1000, 0)));
    assert_eq!((r.status, r.app_code, r.version), (Status::App as u16, account::APP_INSUFFICIENT_FUNDS, 2));
    let r = call(&mut s, frame(1, 0, OP_DEPOSIT, 1, ids[0], 1, &account::amount_args(1, 0)));
    assert_eq!((r.status, r.version), (Status::VersionConflict as u16, 2));
    let r = call(&mut s, frame(1, 4, OP_DEPOSIT, 1, ids[0], 0, &[0; 32]));
    assert_eq!(r.status, Status::BadArgs as u16);
    let r = call(&mut s, frame(9, 0, 0, 1, ids[0], 0, &[]));
    assert_eq!(r.status, Status::BadArgs as u16);
    let r = call(&mut s, frame(3, 0, 0, 1, ids[1], 0, &[]));
    assert_eq!((r.status, r.app_code), (Status::App as u16, account::APP_NOT_EMPTY));
    let r = call(&mut s, frame(1, 0, OP_WITHDRAW, 1, ids[0], 0, &account::amount_args(101, 0)));
    assert_eq!(r.status, 0);
    let r = call(&mut s, frame(3, 0, 0, 1, ids[0], 0, &[]));
    assert_eq!((r.status, r.version, r.flags & 1), (0, 4, 1));
    assert_eq!(balance(&mut s, ids[0]), None);

    let mut bad = srv.connect();
    bad.write_all(&47u32.to_le_bytes()).unwrap();
    assert_eq!(bad.read(&mut [0u8; 1]).unwrap(), 0, "a short frame closes the connection");
    assert_eq!(balance(&mut s, ids[2]), Some(103));

    drop(srv);
    let srv = Server::start(&dir);
    let mut s = srv.connect();
    assert_eq!(balance(&mut s, ids[0]), None);
    for (i, id) in ids.iter().enumerate().skip(1) {
        assert_eq!(balance(&mut s, *id), Some(101 + i as i64));
    }
}

#[test]
fn a_half_closed_client_still_gets_every_reply() {
    let dir = TestDir::new("halfclose");
    let srv = Server::start(&dir);
    let mut s = srv.connect();
    let n = 100u64;
    let mut out = Vec::new();
    for i in 0..n {
        out.extend(frame(2, 0, TYPE_ID, i, ObjectId::NULL, 0, &account::create_args(1, i, b"a@b", b"n")));
    }
    s.write_all(&out).unwrap();
    s.shutdown(std::net::Shutdown::Write).unwrap();
    for i in 0..n {
        let r = read_resp(&mut s);
        assert_eq!((r.status, r.req_id, r.flags & 1), (0, i, 1));
    }
    assert_eq!(s.read(&mut [0u8; 1]).unwrap(), 0);
}

#[test]
fn a_client_that_does_not_read_delays_nobody() {
    let dir = TestDir::new("stalled");
    let srv = Server::start(&dir);
    let mut slow = srv.connect();
    slow.set_write_timeout(Some(Duration::from_millis(300))).unwrap();
    let ask: Vec<u8> = (0..4096).flat_map(|i| frame(4, 0, 0, i, ObjectId::NULL, 0, &[])).collect();
    while slow.write_all(&ask).is_ok() {}
    let mut s = srv.connect();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let r = call(&mut s, frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(1, 1, b"a@b", b"n")));
    assert_eq!((r.status, r.flags & 1), (0, 1));
    // The answers it left unread are still there.
    for i in 0..4096 {
        assert_eq!(read_resp(&mut slow).req_id, i);
    }
}

#[test]
fn the_shard_is_pinned_and_sleeps_when_idle_unless_told_to_spin() {
    let last = allowed_cpus().unwrap().pop().unwrap().to_string();
    let first = allowed_cpus().unwrap()[0].to_string();
    for (flags, cpu, spins) in [
        (&["--shards", "1"][..], &first, false),
        (&["--cpus", &last], &last, false), // one listed CPU is one shard
        (&["--cpus", &last, "--spin"], &last, true),
    ] {
        let dir = TestDir::new("pinned");
        let srv = Server::start_with(&dir, "unlimited", flags);
        let mut s = srv.connect();
        call(&mut s, frame(4, 0, 0, 7, ObjectId::NULL, 0, &[]));
        assert_eq!(&srv.cpus(0), cpu, "{flags:?}");
        let busy = srv.busy();
        assert_eq!(busy > 0.1, spins, "{flags:?}: {busy}");
        call(&mut s, frame(4, 0, 0, 8, ObjectId::NULL, 0, &[]));
    }
    let dir = TestDir::new("pinned");
    let all = allowed_cpus().unwrap();
    let srv = Server::start_with(&dir, "unlimited", &["--shards", "3"]);
    for s in 0..3 {
        assert_eq!(srv.cpus(s), all[usize::from(s) % all.len()].to_string());
    }
    let busy = srv.busy();
    assert!(busy < 0.1, "three idle shards: {busy}");
}

#[test]
fn out_of_descriptors_it_neither_spins_nor_stops_serving() {
    let dir = TestDir::new("fds");
    let srv = Server::start_with(&dir, "24", &["--shards", "1"]);
    let mut first = srv.connect();
    call(&mut first, frame(4, 0, 0, 1, ObjectId::NULL, 0, &[]));
    // The next segment is made after the start, and needs a descriptor too.
    while !dir.path().join("data/wal/s000/spare.tmp").exists() {
        sleep(Duration::from_millis(1));
    }
    let more: Vec<TcpStream> = (0..40).map(|_| srv.connect()).collect();
    sleep(Duration::from_millis(200));
    let busy = srv.busy();
    assert!(busy < 0.1, "{busy}");
    call(&mut first, frame(4, 0, 0, 2, ObjectId::NULL, 0, &[]));
    drop(more);
    let mut late = srv.connect();
    late.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    call(&mut late, frame(4, 0, 0, 3, ObjectId::NULL, 0, &[]));
}

#[test]
fn requests_held_back_are_committed_without_another_event() {
    let dir = TestDir::new("held");
    let srv = Server::start(&dir);
    let mut s = srv.connect();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    // Every group's answers pass the soft bound, so its create runs in a flush.
    let mut out = Vec::new();
    for i in 0..9 {
        out.extend((0..140).flat_map(|_| frame(4, 0, 0, 0, ObjectId::NULL, 0, &[])));
        out.extend(frame(2, 0, TYPE_ID, i, ObjectId::NULL, 0, &account::create_args(1, i, b"a@b", b"n")));
    }
    for _ in 0..20 {
        s.write_all(&out).unwrap();
        // A map answer passes a create still waiting for its commit, as in C++.
        let created = (0..9 * 141).filter(|_| read_resp(&mut s).body.is_empty()).count();
        assert_eq!(created, 9);
    }
}

#[test]
fn a_write_waits_for_the_group_commit_time() {
    for (us, waits) in [("300000", true), ("0", false)] {
        let dir = TestDir::new("groupflag");
        let srv = Server::start_with(&dir, "unlimited", &["--shards", "1", "--group-commit-us", us]);
        let mut s = srv.connect();
        let t = Instant::now();
        call(&mut s, frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(1, 1, b"a@b", b"n")));
        assert_eq!(t.elapsed() >= Duration::from_millis(300), waits, "{us}: {:?}", t.elapsed());
    }
}

/// One caller's requests to one shard run in the order it sent them, whatever shard it asks (RO-1).
#[test]
fn requests_through_another_shard_keep_their_order() {
    let dir = TestDir::new("order");
    let srv = Server::start_with(&dir, "unlimited", &["--shards", "4"]);
    let create = frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(0, 1, b"a@b", b"n"));
    let ids: Vec<ObjectId> = (0..4).map(|s| call(&mut srv.connect_to(s), create.clone()).id).collect();
    let mut entries: Vec<TcpStream> = (0..4).map(|s| srv.connect_to(s)).collect();
    let mut version = 1;
    for round in 0..50u64 {
        let n = 1 + round * 3;
        for (entry, s) in entries.iter_mut().enumerate() {
            // Each expects the version the one before it made, on every object in turn.
            let mut out = Vec::new();
            for i in 0..n {
                for id in &ids {
                    out.extend(frame(1, 0, OP_DEPOSIT, i, *id, version + i, &account::amount_args(1, 0)));
                }
            }
            s.write_all(&out).unwrap();
            for _ in 0..n * 4 {
                let r = read_resp(s);
                assert_eq!((r.status, r.version), (0, version + r.req_id + 1), "entry {entry}, round {round}");
            }
            version += n;
        }
    }
}

#[test]
fn every_request_is_answered_once_under_overload() {
    let dir = TestDir::new("overload");
    let srv = Server::start_with(&dir, "unlimited", &["--shards", "2"]);
    let create = frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(0, 1, b"a@b", b"n"));
    let ids: Vec<ObjectId> = (0..2).map(|s| call(&mut srv.connect_to(s), create.clone()).id).collect();
    let n = 20_000u64;
    let clients: Vec<_> = (0..32u16)
        .map(|c| {
            let (me, other) = (c % 2, ids[usize::from(1 - c % 2)]);
            let mut s = srv.connect_to(me);
            let mut w = s.try_clone().unwrap();
            let out: Vec<u8> = (0..n).flat_map(|i| frame(1, 1, OP_GET_BALANCE, i, other, 0, &[])).collect();
            std::thread::spawn(move || w.write_all(&out).unwrap());
            std::thread::spawn(move || {
                let mut seen = vec![false; n as usize];
                let mut refused = 0;
                for _ in 0..n {
                    let r = read_resp(&mut s);
                    assert!(!std::mem::replace(&mut seen[r.req_id as usize], true), "answered twice");
                    assert_eq!((r.id, r.flags & 2), (other, 2));
                    assert!(r.status == 0 || r.status == 9, "{}", r.status);
                    refused += u64::from(r.status == 9);
                }
                refused
            })
        })
        .collect();
    let refused: u64 = clients.into_iter().map(|c| c.join().unwrap()).sum();
    eprintln!("{refused} of {} refused", 32 * n);
    for s in 0..2 {
        call(&mut srv.connect_to(s), frame(4, 0, 0, 2, ObjectId::NULL, 0, &[]));
    }
}

#[test]
fn a_server_of_four_shards_keeps_everything_across_a_kill() {
    let dir = TestDir::new("fourkill");
    let mut ids = Vec::new();
    for _ in 0..3 {
        let srv = Server::start_with(&dir, "unlimited", &["--shards", "4", "--no-mint-local"]);
        let mut entries: Vec<TcpStream> = (0..4).map(|s| srv.connect_to(s)).collect();
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(balance(&mut entries[i % 4], *id), Some(i as i64));
        }
        for i in 0..400 {
            let args = account::create_args(ids.len() as i64, 1, b"a@b", b"n");
            let r = call(&mut entries[i % 4], frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &args));
            assert_eq!((r.status, r.flags), (0, 1)); // durable, and not forwarded: any shard mints
            ids.push(r.id);
        }
    }
    // The n-th was asked of shard n % 4.
    assert!((0..4).all(|s| ids.iter().skip(s).step_by(4).any(|id| usize::from(owner(*id, 4)) != s)));
}

#[test]
fn only_so_many_requests_are_at_other_shards() {
    let dir = TestDir::new("pending");
    let srv = Server::start_with(&dir, "unlimited", &["--shards", "2", "--pending-budget", "2"]);
    let create = |near| frame(2, 0, TYPE_ID, 1, near, 0, &account::create_args(0, 1, b"a@b", b"n"));
    let ids = [0, 1].map(|s| call(&mut srv.connect_to(s), create(ObjectId::NULL)).id);
    let mut s = srv.connect();
    for _ in 0..20 {
        // One write, so all are read in one turn.
        let get = |i: u64, id| frame(1, 0, OP_GET_BALANCE, i, id, 0, &[]);
        let all = [get(0, ids[1]), get(1, ids[1]), get(2, ids[1]), get(3, ids[0]), create(ids[1])];
        s.write_all(&all.concat()).unwrap();
        let mut got: Vec<Resp> = all.iter().map(|_| read_resp(&mut s)).collect();
        got.sort_by_key(|r| (r.req_id, r.id != ObjectId::NULL));
        let short: Vec<_> = got.iter().map(|r| (r.req_id, r.status, r.flags & 2, r.id)).collect();
        let null = ObjectId::NULL;
        assert_eq!(
            short,
            [(0, 0, 2, ids[1]), (1, 9, 2, null), (1, 0, 2, ids[1]), (2, 9, 2, ids[1]), (3, 0, 0, ids[0])]
        );
    }
}

#[test]
fn the_admission_flags_reach_the_shard() {
    for budget in ["--waiter-budget-bytes", "--wal-buffer-budget-bytes"] {
        let dir = TestDir::new("budget");
        let srv = Server::start_with(&dir, "unlimited", &[budget, "1"]);
        let mut s = srv.connect();
        let create = frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(0, 1, b"a@b", b"n"));
        // Two in one write are run in one turn, before the first is durable.
        s.write_all(&[create.clone(), create].concat()).unwrap();
        assert_eq!([read_resp(&mut s).status, read_resp(&mut s).status], [9, 0], "{budget}");
    }
}

/// Requests and lookups between shards are on their way when it is told to stop: it ends, as C++'s Engine::stop may not, and
/// loses no acknowledged write.
#[test]
fn it_stops_with_requests_between_shards_on_their_way() {
    let dir = TestDir::new("stop");
    let create = frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(0, 1, b"a@b", b"n"));
    let mut ids: Vec<ObjectId> = Vec::new();
    let mut acked = [0u64; 4];
    for round in 0..8 {
        let mut srv = Server::start_with(&dir, "unlimited", &["--shards", "4"]);
        if ids.is_empty() {
            ids = (0..4).map(|s| call(&mut srv.connect_to(s), create.clone()).id).collect();
        }
        let clients: Vec<_> = (0..4u16)
            .map(|s| {
                // Only this client writes this object, through a shard that does not own it.
                let (id, mut c) = (ids[usize::from(s)], srv.connect_to((s + 1) % 4));
                std::thread::spawn(move || {
                    let find = [&1u32.to_le_bytes()[..], &[0; 4], b"a@b"].concat();
                    let out: Vec<u8> = (0..64)
                        .flat_map(|i| match i % 8 {
                            0 => frame(6, 0, account::EMAIL_INDEX, i, ObjectId::NULL, 0, &find),
                            _ => frame(1, 0, OP_DEPOSIT, i, id, 0, &account::amount_args(1, 0)),
                        })
                        .collect();
                    let mut last = 0;
                    while c.write_all(&out).is_ok() {
                        for _ in 0..64 {
                            let mut b = [0u8; 48];
                            if c.read_exact(&mut b).is_err() {
                                return last;
                            }
                            let body = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize - 48;
                            if c.read_exact(&mut vec![0u8; body]).is_err() {
                                return last;
                            }
                            if b[6] == 0 && b[16] % 8 != 0 {
                                last = u64::from_le_bytes(b[40..48].try_into().unwrap());
                            }
                        }
                    }
                    last
                })
            })
            .collect();
        sleep(Duration::from_millis(100 + round * 7));
        let told = Instant::now();
        assert!(Command::new("kill").arg(srv.0.id().to_string()).status().unwrap().success());
        while srv.0.try_wait().unwrap().is_none_or(|st| {
            assert_eq!(st.code(), Some(0));
            false
        }) {
            assert!(told.elapsed() < Duration::from_secs(5), "it did not stop");
            sleep(Duration::from_millis(1));
        }
        for (a, c) in acked.iter_mut().zip(clients) {
            *a = c.join().unwrap().max(*a);
        }
        let srv = Server::start_with(&dir, "unlimited", &["--shards", "4"]);
        for (id, a) in ids.iter().zip(acked) {
            let r = call(&mut srv.connect(), frame(1, 0, OP_GET_BALANCE, 1, *id, 0, &[]));
            assert!(a > 1 && r.version >= a, "{} < {a}", r.version);
        }
    }
}

/// The part of a lookup that waits for another shard's log when the server is told to stop still reaches the client.
#[test]
fn a_stop_answers_a_lookup_that_waits_for_another_shard() {
    let dir = TestDir::new("stop-lookup");
    for round in 0..5 {
        let admin = free_ports(1);
        let flags = ["--shards", "2", "--group-commit-us", "20000000", "--admin-port", &admin.to_string()];
        let mut srv = Server::start_with(&dir, "unlimited", &flags);
        let shows = |what: &str| {
            let start = Instant::now();
            while !ask(admin, "GAUGES").split_whitespace().any(|w| w == what) {
                assert!(start.elapsed() < Duration::from_secs(5), "{what}: {}", ask(admin, "GAUGES"));
            }
        };
        let (mut near, mut far) = (srv.connect_to(0), srv.connect_to(1));
        let key = format!("{round}@b");
        let create = account::create_args(0, 1, key.as_bytes(), b"n");
        far.write_all(&frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &create)).unwrap();
        shows("s1.waiters_now=1");
        let find = [&9u32.to_le_bytes()[..], &[0; 4], key.as_bytes()].concat();
        near.write_all(&frame(6, 0, account::EMAIL_INDEX, 2, ObjectId::NULL, 0, &find)).unwrap();
        shows("s1.waiters_now=2");
        assert!(Command::new("kill").arg(srv.0.id().to_string()).status().unwrap().success());
        let (made, found) = (read_resp(&mut far), read_resp(&mut near));
        assert_eq!((made.status, found.status, found.body), (0, 0, made.id.to_bytes().to_vec()));
        assert!(srv.0.wait().unwrap().success());
    }
}

/// Clients that never pause cannot hold up a stop.
#[test]
fn it_stops_under_requests_that_never_end() {
    let dir = TestDir::new("blast");
    let mut srv = Server::start_with(&dir, "unlimited", &["--shards", "4"]);
    let create = frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(0, 1, b"a@b", b"n"));
    for c in 0..16 {
        let mut s = srv.connect_to(c % 4);
        let reads = frame(1, 0, OP_GET_BALANCE, 1, call(&mut s, create.clone()).id, 0, &[]).repeat(512);
        let mut answers = s.try_clone().unwrap();
        std::thread::spawn(move || std::io::copy(&mut answers, &mut std::io::sink()));
        std::thread::spawn(move || while s.write_all(&reads).is_ok() {});
    }
    sleep(Duration::from_millis(500));
    assert!(Command::new("kill").arg(srv.0.id().to_string()).status().unwrap().success());
    let told = Instant::now();
    while srv.0.try_wait().unwrap().is_none_or(|st| {
        assert_eq!(st.code(), Some(0));
        false
    }) {
        assert!(told.elapsed() < Duration::from_secs(5), "it did not stop");
        sleep(Duration::from_millis(1));
    }
}

/// Reads behind a slow commit log nothing, so only the budget keeps their answers from piling up without end.
#[test]
fn reads_behind_a_slow_commit_are_refused_past_the_waiter_budget() {
    const READS: usize = 200_000;
    let dir = TestDir::new("pile");
    let srv = Server::start_with(&dir, "unlimited", &["--shards", "1", "--group-commit-us", "2000000"]);
    let mut s = srv.connect();
    let id = call(&mut s, frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(0, 1, b"a@b", b"n"))).id;
    let mut all = frame(1, 0, OP_DEPOSIT, 1, id, 0, &account::amount_args(1, 1));
    all.extend(frame(1, 0, OP_GET_BALANCE, 2, id, 0, &[]).repeat(READS));
    let mut out = s.try_clone().unwrap();
    let writer = std::thread::spawn(move || out.write_all(&all).unwrap());
    let refused = (0..=READS).filter(|_| read_resp(&mut s).status == 9).count();
    writer.join().unwrap();
    // One answer with a balance counts for 272 bytes, in C++ too.
    assert_eq!(READS + 1 - refused, (32 << 20) / 272);
}

/// A shard that breaks takes the whole server with it, as in C++, and nothing acknowledged is lost.
#[cfg(feature = "faults")]
#[test]
fn a_broken_operation_ends_the_server() {
    use std::os::unix::process::ExitStatusExt;
    let dir = TestDir::new("broken");
    let start = || Server::start_with(&dir, "unlimited", &["--shards", "3"]);
    let mut srv = start();
    let id =
        call(&mut srv.connect(), frame(2, 0, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(7, 1, b"a@b", b"n")))
            .id;
    for (op, says) in [
        (
            account::OP_TOO_LONG,
            "\nsnc: handler contract violated: result larger than max_result (op Account.too_long)\n",
        ),
        (account::OP_PANIC, ":\nasked to\n"),
    ] {
        let mut s = srv.connect_to((owner(id, 3) + 1) % 3);
        s.write_all(&frame(1, 0, op, 1, id, 0, &[])).unwrap();
        let asked = Instant::now();
        let end = loop {
            match srv.0.try_wait().unwrap() {
                None => assert!(asked.elapsed() < Duration::from_secs(5), "it runs on"),
                Some(st) => break st.signal(),
            }
            sleep(Duration::from_millis(1));
        };
        assert_eq!(end, Some(6));
        assert!(!matches!(s.read(&mut [0]), Ok(1..)), "it was answered");
        let log = std::fs::read_to_string(dir.path().join("stderr")).unwrap();
        assert!(log.contains(says), "{log}");
        srv = start();
        assert_eq!(balance(&mut srv.connect(), id), Some(7));
    }
}

/// Said as in C++, so that an operator knows to seed the standbys again.
#[test]
fn a_new_history_is_announced() {
    let dir = TestDir::new("history");
    let says = || {
        drop(Server::start_with(&dir, "unlimited", &["--shards", "2"]));
        let log = std::fs::read_to_string(dir.path().join("stderr")).unwrap();
        log.lines().filter(|l| l.contains("history")).map(String::from).collect::<Vec<_>>()
    };
    assert!(says().is_empty());
    let new = "new history; its standbys must be reseeded (AFR-R-33)";
    let file = dir.path().join("data/history");
    std::fs::write(&file, "x").unwrap();
    assert_eq!(says(), [format!("snc: a damaged history file: {new}")]);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(says(), [format!("snc: no history file: {new}")]);
    for (s, n) in [(0, 5), (1, 3)] {
        let seg = dir.path().join(format!("data/wal/s00{s}/0000000000000001.wal"));
        let head = std::fs::read(&seg).unwrap()[..4096].to_vec();
        std::fs::write(&seg, log(&head, &[&account_records(1..n + 1, false, |_| true)])).unwrap();
    }
    assert_eq!(says(), [format!("snc: recovery dropped an incomplete atomic group (stream 1, LSN 3): {new}")]);
    assert!(says().is_empty());
}

/// SNC_TRACE=1: a long turn and the answers it delayed, in the C++ server's words (docs/TRACING.md).
#[test]
fn a_stalled_shard_leaves_trace_lines() {
    let dir = TestDir::new("server-trace");
    let admin = free_ports(1);
    let s =
        Server::start_with(&dir, "unlimited", &["--shards", "2", "--debug-admin", "--admin-port", &admin.to_string()]);
    let ask = |line: &str| ask(admin, line);
    ask("STATUS");
    let shows = |event: &str| -> Vec<Vec<(String, String)>> {
        let log = std::fs::read_to_string(dir.path().join("stderr")).unwrap();
        let of = |l: &str| {
            let mut words = l.strip_prefix("T ")?.split(' ');
            assert!(words.next()?.parse::<u64>().is_ok() && words.next()? == s.0.id().to_string(), "{l}");
            (words.next()? == event).then(|| {
                words.map(|w| w.split_once('=').map(|(k, v)| (k.into(), v.into())).expect(l)).collect::<Vec<_>>()
            })
        };
        log.lines().filter_map(of).collect()
    };
    let slow = shows("admin_heavy_slow").len();
    assert_eq!(ask("DEBUG STALL 1 150"), "OK\n");
    ask("STATUS");
    sleep(Duration::from_millis(50));
    let long = shows("shard_long_iter").pop().unwrap();
    let names: Vec<_> = long.iter().map(|(k, _)| &**k).collect();
    assert_eq!(
        names,
        "shard total_ms drain_ms inject_ms injected io_ms poll_ms publish_ms".split(' ').collect::<Vec<_>>()
    );
    let of = |line: &[(String, String)], k: &str| line.iter().find(|f| f.0 == k).unwrap().1.parse::<f64>().unwrap();
    assert!(of(&long, "shard") == 1.0 && of(&long, "inject_ms") >= 150.0 && of(&long, "injected") >= 1.0, "{long:?}");
    assert!((of(&long, "total_ms") - of(&long, "inject_ms")).abs() < 20.0, "{long:?}");
    let answers = shows("admin_heavy_slow");
    let last = answers.last().unwrap();
    assert!(answers.len() == slow + 1 && last[0] == ("verb".into(), "STATUS".into()), "{answers:?}");
    let [total, queue, run] = ["total_ms", "queue_ms", "run_ms"].map(|k| of(last, k));
    assert!(run > 100.0 && queue < 20.0 && total >= run, "{last:?}");
    // Waiting for work is no long turn.
    sleep(Duration::from_millis(300));
    ask("STATUS");
    sleep(Duration::from_millis(50));
    assert!(shows("shard_long_iter").iter().all(|l| of(l, "poll_ms") < 250.0));
}
