#![allow(unused, dead_code)]

mod common;

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use common::{Rng, seed};
use snc_core::account::*;
use snc_core::lease::Leases;
use snc_core::testdir::{TestDir, free_ports, snapshot};
use snc_core::wal::{self, Record};
use snc_core::{Durability, ExecOptions, ObjectId, OpenError, Reply, Shard, Status, init, owner, replay};

const EXEC: u8 = 1;
const CREATE: u8 = 2;
const DELETE: u8 = 3;
const TOPOLOGY: u8 = 4;
const CLUSTER: u8 = 5;
const ALLOW_UNDURABLE: u8 = 1;
const APPLIED: u8 = 2;
const RESP_DURABLE: u8 = 1;
const RESP_FORWARDED: u8 = 2;

/// A server being started briefly holds copies of this process's descriptors, a shard's lock included.
static ONE: Mutex<()> = Mutex::new(());

/// A server of either engine, and one connection to each of its shards.
struct Client {
    child: Child,
    conns: Vec<TcpStream>,
    /// The shard asked.
    entry: usize,
    next_req: u64,
}

/// A one-witness lease authority beside the C++ server (docs/AFR_LEASE_BLOCKS_FIRST_START.md LB-3),
/// its identity asked once and pinned for every start.
struct Authority {
    child: Child,
    port: u16,
    id: String,
}

impl Authority {
    fn start(bin: &Path, state: &Path) -> Authority {
        let port = free_ports(1);
        let child = Command::new(bin.with_file_name("snc_witness"))
            .args(["--port", &port.to_string(), "--new-state", "1", "--state"])
            .arg(state)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let id = loop {
            let out = Command::new(bin.with_file_name("snc_ctl"))
                .args(["--control", &format!("127.0.0.1:{port}"), "lease-authority"])
                .output()
                .unwrap();
            if out.status.success() {
                break String::from_utf8(out.stdout).unwrap().trim().to_string();
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "no lease authority identity from snc_witness on {port}"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        Authority { child, port, id }
    }

    fn leases(&self) -> Leases {
        Leases::from_witnesses(u64::from_str_radix(&self.id, 16).unwrap(), vec![([127, 0, 0, 1], self.port).into()])
    }
}

impl Drop for Authority {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Client {
    fn start(bin: &Path, dir: &Path, auth: &Authority, shards: u16) -> Client {
        let port = free_ports(shards);
        let child = Command::new(bin)
            .args([
                "--shards",
                &shards.to_string(),
                "--port",
                &port.to_string(),
                "--leases",
                &format!("127.0.0.1:{}", auth.port),
            ])
            .args(["--lease-authority", &auth.id, "--data-dir"])
            .arg(dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let connect = |port| loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(c) => {
                    c.set_nodelay(true).unwrap();
                    break c;
                }
                Err(_) if start.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => panic!("{} did not listen on {port}: {e}", bin.display()),
            }
        };
        let conns = (port..port + shards).map(connect).collect();
        Client { child, conns, entry: 0, next_req: 1 }
    }

    fn call(&mut self, kind: u8, flags: u8, op: u32, target: ObjectId, expected_version: u64, args: &[u8]) -> Reply {
        let mut f = Vec::with_capacity(48 + args.len());
        f.extend_from_slice(&((48 + args.len()) as u32).to_le_bytes());
        f.extend_from_slice(&[kind, flags, 0, 0]);
        f.extend_from_slice(&op.to_le_bytes());
        f.extend_from_slice(&0u32.to_le_bytes());
        f.extend_from_slice(&self.next_req.to_le_bytes());
        f.extend_from_slice(&target.to_bytes());
        f.extend_from_slice(&expected_version.to_le_bytes());
        f.extend_from_slice(args);
        let conn = &mut self.conns[self.entry];
        conn.write_all(&f).unwrap();
        let mut h = [0u8; 48];
        conn.read_exact(&mut h).unwrap();
        let len = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
        assert_eq!(u64::from_le_bytes(h[16..24].try_into().unwrap()), self.next_req);
        self.next_req += 1;
        let mut result = vec![0u8; len - 48];
        conn.read_exact(&mut result).unwrap();
        let (id, shards) = (ObjectId::from_bytes(&h[24..40]), self.conns.len() as u16);
        assert_eq!(u16::from_le_bytes(h[10..12].try_into().unwrap()), owner(id, shards));
        let foreign = !matches!(kind, TOPOLOGY | CLUSTER)
            && (kind != CREATE || !target.is_null())
            && usize::from(owner(target, shards)) != self.entry;
        assert_eq!(h[5] & RESP_FORWARDED != 0, foreign, "kind {kind} for {target} at shard {}", self.entry);
        let status = match u16::from_le_bytes(h[6..8].try_into().unwrap()) {
            0 => Status::Ok,
            1 => Status::NotFound,
            2 => Status::TypeMismatch,
            3 => Status::UnknownOp,
            4 => Status::BadArgs,
            5 => Status::VersionConflict,
            6 => Status::App,
            s => panic!("C++ status {s} has no Rust counterpart"),
        };
        Reply {
            status,
            app_code: u16::from_le_bytes(h[8..10].try_into().unwrap()),
            version: u64::from_le_bytes(h[40..48].try_into().unwrap()),
            durable: h[5] & RESP_DURABLE != 0,
            id,
            result,
        }
    }

    fn kill(self) {}
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn cxx_bin() -> PathBuf {
    std::env::var_os("SNC_CXX_SERVER").expect("set SNC_CXX_SERVER to a built snc_server").into()
}

/// DUET PROBE: the PR's 5.9 MiB flush, torn at three places, served by C++ snc_server.
#[test]
#[ignore]
fn duet_cxx_server_opens_a_torn_large_flush() {
    let bin = cxx_bin();
    let (w, d) = (TestDir::new("duet-w"), TestDir::new("duet-torn"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&bin, &w.path().join("state"));
    init(d.path(), &auth.leases()).unwrap();
    let mut s = Shard::open_with(d.path(), &auth.leases(), &snc_core::testdir::seg(4 << 20)).unwrap();
    let made = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
    let id = s.wait(made).id;
    let applied = ExecOptions { durability: Durability::Applied, ..Default::default() };
    let n = 24_000u64;
    for _ in 0..n {
        let p = s.execute(id, OP_DEPOSIT, &amount_args(1, 1), applied);
        let _ = s.ready(p).unwrap();
    }
    s.commit();
    let p = s.execute(id, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default());
    s.wait(p);
    drop(s);
    let segs = wal::segments(d.path(), 0).unwrap();
    println!("segments {segs:?}");
    let sdir = wal::stream_dir(d.path(), 0);
    std::fs::remove_file(sdir.join(format!("{:016x}.wal", n + 2))).unwrap();
    let pristine = PathBuf::from(format!("{}.pristine", d.path().display()));
    assert!(Command::new("cp").arg("-a").arg(d.path()).arg(&pristine).status().unwrap().success());
    let whole = std::fs::read(sdir.join(format!("{:016x}.wal", 2))).unwrap();
    println!("flush segment bytes {}", whole.len());
    for torn in [0usize, 4096, 2 * 4096, whole.len() / 2] {
        let _ = std::fs::remove_dir_all(d.path());
        assert!(Command::new("cp").arg("-a").arg(&pristine).arg(d.path()).status().unwrap().success());
        let mut b = whole.clone();
        if torn != 0 {
            b[torn..torn + 4096].fill(0);
        }
        std::fs::write(sdir.join(format!("{:016x}.wal", 2)), &b).unwrap();
        let rust = snc_core::recover(d.path()).map(|(st, _, _)| st[&id].version).map_err(|e| format!("{e:?}"));
        let mut c = Client::start(&bin, d.path(), &auth, 1);
        let r = c.call(EXEC, 0, OP_GET, id, 0, &[]);
        println!("| torn at {torn} | Rust {rust:?} | C++ snc_server {:?} v{} |", r.status, r.version);
        drop(c);
    }
    let _ = std::fs::remove_dir_all(&pristine);
}

fn fr(kind: u8, flags: u8, op: u32, req_id: u64, target: ObjectId, expected: u64, args: &[u8]) -> Vec<u8> {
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

/// (req_id, status, flags, id, version)
fn rr(s: &mut TcpStream) -> (u64, u16, u8, ObjectId, u64) {
    let mut h = [0u8; 48];
    s.read_exact(&mut h).unwrap();
    let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    let mut body = vec![0u8; len - 48];
    s.read_exact(&mut body).unwrap();
    (
        u64::from_le_bytes(h[16..24].try_into().unwrap()),
        u16::from_le_bytes(h[6..8].try_into().unwrap()),
        h[5],
        ObjectId::from_bytes(&h[24..40]),
        u64::from_le_bytes(h[40..48].try_into().unwrap()),
    )
}

struct Srv {
    child: Child,
    port: u16,
}
impl Drop for Srv {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn srv(cxx: bool, auth: &Authority, dir: &Path, flags: &[&str]) -> Srv {
    let port = free_ports(4);
    let bin = if cxx { cxx_bin() } else { PathBuf::from(env!("CARGO_BIN_EXE_snc_rs_server")) };
    let child = Command::new(bin)
        .args(flags)
        .args(["--port", &port.to_string(), "--leases", &format!("127.0.0.1:{}", auth.port), "--lease-authority", &auth.id, "--data-dir"])
        .arg(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let shards: u16 = flags.iter().position(|f| *f == "--shards").map(|i| flags[i + 1].parse().unwrap()).unwrap_or(1);
    for p in port..port + shards {
        while TcpStream::connect(("127.0.0.1", p)).is_err() {
            assert!(start.elapsed() < Duration::from_secs(20), "no listen");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    Srv { child, port }
}

fn conn(s: &Srv, shard: u16) -> TcpStream {
    let c = TcpStream::connect(("127.0.0.1", s.port + shard)).unwrap();
    c.set_nodelay(true).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    c
}

/// Same scripts on both engines; prints and compares the answers.
#[test]
#[ignore]
fn duet_admission_same_on_both() {
    let bin = cxx_bin();
    let w = TestDir::new("duet-adm-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&bin, &w.path().join("state"));
    let create = |req, near| fr(CREATE, 0, TYPE_ID, req, near, 0, &create_args(0, 1, b"a@b", b"n"));
    let mut report = Vec::new();
    for cxx in [true, false] {
        let name = if cxx { "C++" } else { "Rust" };
        // 1: pending budget 2, two shards, 50 rounds.
        {
            let d = TestDir::new("duet-adm-p");
            let s = srv(cxx, &auth, d.path(), &["--shards", "2", "--pending-budget", "2"]);
            let mut c0 = conn(&s, 0);
            let mut c1 = conn(&s, 1);
            c0.write_all(&create(1, ObjectId::NULL)).unwrap();
            let id0 = rr(&mut c0).3;
            c1.write_all(&create(1, ObjectId::NULL)).unwrap();
            let id1 = rr(&mut c1).3;
            let name_of = |id: ObjectId| if id == id0 { "id0" } else if id == id1 { "id1" } else if id == ObjectId::NULL { "null" } else { "new" };
            let mut rounds = std::collections::BTreeMap::new();
            for _ in 0..50 {
                let get = |i: u64, id| fr(EXEC, 0, OP_GET_BALANCE, i, id, 0, &[]);
                let all = [get(0, id1), get(1, id1), get(2, id1), get(3, id0), create(4, id1), get(5, id1)];
                c0.write_all(&all.concat()).unwrap();
                let mut got: Vec<_> = all.iter().map(|_| rr(&mut c0)).collect();
                got.sort_by_key(|r| r.0);
                let short: Vec<String> = got.iter().map(|r| format!("{}:{}:{}:{}", r.0, r.1, r.2 & 2, name_of(r.3))).collect();
                *rounds.entry(short.join(" ")).or_insert(0) += 1;
            }
            report.push(format!("{name} pending-budget 2, 50 rounds: {rounds:?}"));
        }
        // 2: WAL budget 1 byte and waiter budget 1 byte: three durable deposits in one write, then one more alone.
        for flag in ["--wal-buffer-budget-bytes", "--waiter-budget-bytes"] {
            let d = TestDir::new("duet-adm-b");
            let s = srv(cxx, &auth, d.path(), &["--shards", "1", flag, "1"]);
            let mut c = conn(&s, 0);
            c.write_all(&[create(1, ObjectId::NULL), create(2, ObjectId::NULL)].concat()).unwrap();
            let creates = [rr(&mut c), rr(&mut c)];
            let id = creates.iter().find(|r| r.1 == 0).unwrap().3;
            let dep = |i| fr(EXEC, 0, OP_DEPOSIT, i, id, 0, &amount_args(5, 1));
            c.write_all(&[dep(3), dep(4), dep(5)].concat()).unwrap();
            let deps: Vec<_> = (0..3).map(|_| rr(&mut c)).collect();
            c.write_all(&dep(6)).unwrap();
            let after = rr(&mut c);
            c.write_all(&fr(EXEC, 0, OP_GET_BALANCE, 7, id, 0, &[])).unwrap();
            let get = rr(&mut c);
            // An undurable (applied) burst: 3 in one write.
            let app = |i| fr(EXEC, APPLIED, OP_DEPOSIT, i, id, 0, &amount_args(5, 1));
            c.write_all(&[app(8), app(9), app(10)].concat()).unwrap();
            let apps: Vec<_> = (0..3).map(|_| rr(&mut c)).collect();
            let st = |v: &[(u64, u16, u8, ObjectId, u64)]| v.iter().map(|r| format!("{}:{}", r.0, r.1)).collect::<Vec<_>>().join(" ");
            report.push(format!(
                "{name} {flag} 1: creates [{}] deposits [{}] alone [{}:{} v{}] get v{} applied burst [{}]",
                st(&creates), st(&deps), after.0, after.1, after.4, get.4, st(&apps)
            ));
        }
    }
    for l in &report {
        println!("{l}");
    }
    std::fs::write("/tmp/duet772/out/probes/admission_cross_engine.txt", report.join("\n") + "\n").unwrap();
}
