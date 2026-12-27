//! Differential test against the C++ engine (the behavioral reference): the same random Account
//! operation sequence goes to `snc_server --shards 1` over its wire protocol (include/snc/wire.h)
//! and to the Rust shard, and every reply is compared; then both restart and their recovered
//! states are compared; then the Rust WAL reader decodes the C++ engine's WAL and must agree too.
//!
//! Needs a built C++ server: SNC_CXX_SERVER=/path/to/snc_server cargo test -- --ignored

mod common;

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use common::{Rng, seed};
use snc_core::account::*;
use snc_core::lease::Leases;
use snc_core::testdir::{TestDir, snapshot};
use snc_core::wal::{self, Record};
use snc_core::{Durability, ExecOptions, ObjectId, OpenError, Reply, Shard, Status, init, replay};

const EXEC: u8 = 1;
const CREATE: u8 = 2;
const DELETE: u8 = 3;
const ALLOW_UNDURABLE: u8 = 1;
const APPLIED: u8 = 2;
const RESP_DURABLE: u8 = 1;

/// A server being started briefly holds copies of this process's descriptors, a shard's lock included.
static ONE: Mutex<()> = Mutex::new(());

struct Cxx {
    child: Child,
    conn: TcpStream,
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
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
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

impl Cxx {
    fn start(bin: &Path, dir: &Path, auth: &Authority) -> Cxx {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let child = Command::new(bin)
            .args(["--shards", "1", "--port", &port.to_string(), "--leases", &format!("127.0.0.1:{}", auth.port)])
            .args(["--lease-authority", &auth.id, "--data-dir"])
            .arg(dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let conn = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(c) => break c,
                Err(_) if start.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => panic!("snc_server did not listen on {port}: {e}"),
            }
        };
        conn.set_nodelay(true).unwrap();
        Cxx { child, conn, next_req: 1 }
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
        self.conn.write_all(&f).unwrap();
        let mut h = [0u8; 48];
        self.conn.read_exact(&mut h).unwrap();
        let len = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
        assert_eq!(u64::from_le_bytes(h[16..24].try_into().unwrap()), self.next_req);
        self.next_req += 1;
        let mut result = vec![0u8; len - 48];
        self.conn.read_exact(&mut result).unwrap();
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
            id: ObjectId::from_bytes(&h[24..40]),
            result,
        }
    }

    fn kill(self) {}
}

impl Drop for Cxx {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One generated request, applied to both engines.
struct Req {
    kind: u8,
    op: u32,
    handle: Option<usize>,
    args: Vec<u8>,
    expected_version: u64,
    opts: ExecOptions,
}

fn flags(o: &ExecOptions) -> u8 {
    (if o.allow_undurable { ALLOW_UNDURABLE } else { 0 })
        | (if o.durability == Durability::Applied { APPLIED } else { 0 })
}

fn email(rng: &mut Rng) -> Vec<u8> {
    let n = if rng.chance(3) { 65 + rng.below(10) } else { rng.below(65) };
    rng.bytes(n as usize)
}

fn generate(rng: &mut Rng, handles: usize, versions: &[u64]) -> Req {
    let handle = (handles > 0 && !rng.chance(3)).then(|| rng.below(handles as u64) as usize);
    let mut r =
        Req { kind: EXEC, op: OP_GET, handle, args: Vec::new(), expected_version: 0, opts: ExecOptions::default() };
    let amount = match rng.below(10) {
        0 => 0,
        1 => -(rng.below(100) as i64),
        2 => i64::MAX - rng.below(3) as i64,
        _ => 1 + rng.below(1000) as i64,
    };
    match rng.below(20) {
        0..=3 => {
            r.kind = CREATE;
            r.op = TYPE_ID;
            r.handle = None;
            let bal = match rng.below(20) {
                0..=1 => -1,
                2 => i64::MAX - 5,
                3..=8 => 0,
                _ => rng.below(5000) as i64,
            };
            r.args = create_args(bal, rng.next(), &email(rng), &{
                let n = rng.below(110) as usize;
                rng.bytes(n)
            });
            if rng.chance(3) {
                let n = rng.below(r.args.len() as u64) as usize;
                r.args.truncate(n);
            } else if rng.chance(3) {
                r.args.push(0);
            } else if rng.chance(2) {
                // Not 1 or 2: the C++ engine's runtime-internal types (sessions, slot state), which
                // this slice does not have. There a client create answers E_BAD_ARGS, here
                // E_TYPE_MISMATCH: a known, recorded difference.
                r.op = 3 + rng.below(300) as u32;
            }
        }
        4..=6 => r.op = OP_GET,
        7..=8 => r.op = OP_GET_BALANCE,
        9..=11 => {
            r.op = OP_DEPOSIT;
            r.args = amount_args(amount, rng.next());
        }
        12..=14 => {
            r.op = OP_WITHDRAW;
            r.args = amount_args(amount, rng.next());
        }
        15 => {
            r.op = OP_SET_EMAIL;
            r.args = set_email_args(rng.next(), &email(rng));
        }
        16..=17 => r.kind = DELETE,
        _ => {
            r.op = [OP_CREATE, OP_DELETE, 999, 0, 1100][rng.below(5) as usize];
            r.args = {
                let n = rng.below(20) as usize;
                rng.bytes(n)
            };
        }
    }
    if rng.chance(5) && r.kind == EXEC {
        r.args.push(1); // too long, or wrong size
    }
    if r.kind != CREATE && rng.chance(15) {
        let cur = r.handle.map_or(1, |h| versions[h]);
        r.expected_version = if rng.chance(50) { cur } else { cur + 1 + rng.below(3) };
    }
    if rng.chance(15) {
        r.opts.durability = Durability::Applied;
    }
    if rng.chance(15) {
        r.opts.allow_undurable = true;
    }
    r.opts.expected_version = r.expected_version;
    r
}

/// Whether an OK reply's `durable` flag is deterministic: one that waited says durable; one that
/// did not reflects when the group commit happened to run.
fn waited(r: &Req) -> bool {
    match (r.kind, r.op) {
        (CREATE, _) => true,
        (EXEC, OP_GET | OP_GET_BALANCE) => !r.opts.allow_undurable,
        _ => r.opts.durability == Durability::Durable,
    }
}

fn mutates(r: &Req) -> bool {
    r.kind == DELETE || (r.kind == EXEC && matches!(r.op, OP_DEPOSIT | OP_WITHDRAW | OP_SET_EMAIL))
}

fn norm(mut r: Reply, waited: bool) -> (Status, u16, u64, Option<bool>, Vec<u8>, bool) {
    if r.status != Status::Ok {
        r.result.clear();
    }
    (r.status, r.app_code, r.version, waited.then_some(r.durable), r.result, r.id.is_null())
}

fn cxx_bin() -> PathBuf {
    std::env::var_os("SNC_CXX_SERVER").expect("set SNC_CXX_SERVER to a built snc_server").into()
}

fn get_all(cxx: &mut Cxx, rs: &mut Shard, handles: &[(ObjectId, ObjectId)]) -> Vec<(Reply, Reply)> {
    handles
        .iter()
        .map(|&(c, r)| {
            let a = cxx.call(EXEC, 0, OP_GET, c, 0, &[]);
            let p = rs.execute(r, OP_GET, &[], ExecOptions::default());
            (a, rs.wait(p))
        })
        .collect()
}

#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn same_operations_same_answers_as_the_cxx_engine() {
    let _one = ONE.lock();
    let bin = cxx_bin();
    let steps: usize = std::env::var("SNC_DIFF_STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(3000);
    let (cd, rd) = (TestDir::new("diff-cxx"), TestDir::new("diff-rs"));
    std::fs::create_dir_all(cd.path()).unwrap();
    let wd = TestDir::new("diff-witness");
    std::fs::create_dir_all(wd.path()).unwrap();
    let auth = Authority::start(&bin, &wd.path().join("state"));
    init(rd.path(), &auth.leases()).unwrap();
    let mut cxx = Cxx::start(&bin, cd.path(), &auth);
    let mut rs = Shard::open(rd.path(), &auth.leases()).unwrap();
    let mut rng = Rng(seed());
    let mut handles: Vec<(ObjectId, ObjectId)> = Vec::new();
    let mut versions: Vec<u64> = Vec::new();
    let missing = (ObjectId::new(0xdead, 1), ObjectId::new(0xdead, 1));
    let mut counts: HashMap<(Status, u16), u64> = HashMap::new();
    for step in 0..steps {
        let r = generate(&mut rng, handles.len(), &versions);
        let (ct, rt) = r.handle.map_or(missing, |h| handles[h]);
        let a = cxx.call(r.kind, flags(&r.opts), r.op, ct, r.expected_version, &r.args);
        let p = match r.kind {
            CREATE => rs.create(r.op, &r.args),
            DELETE => rs.delete(rt, r.opts),
            _ => rs.execute(rt, r.op, &r.args, r.opts),
        };
        let b = rs.wait(p);
        let (a_id, b_id) = (a.id, b.id);
        *counts.entry((b.status, b.app_code)).or_default() += 1;
        // A refusal after the lookup waits (R-U7-1) unless opted out, and then both engines say durable.
        // An opted-out one, and E_NOT_FOUND on a tombstone, depend on group-commit timing.
        let refusal = a.status != Status::Ok && a.status != Status::NotFound && r.kind != CREATE;
        let lazy = r.opts.allow_undurable || (r.opts.durability == Durability::Applied && mutates(&r));
        let check_durable = if a.status == Status::Ok { waited(&r) } else { refusal && !lazy };
        if check_durable && refusal {
            assert!(b.durable, "step {step}: a refusal after the lookup waits (R-U7-1): {b:?}");
        }
        let (na, nb) = (norm(a, check_durable), norm(b, check_durable));
        if r.kind == CREATE && nb.0 != Status::Ok {
            assert!(nb.5, "step {step}: a refused create answered an ID");
        }
        assert_eq!(
            na,
            nb,
            "step {step}: kind {} op {} args {} bytes, expected_version {}, opts {:?}",
            r.kind,
            r.op,
            r.args.len(),
            r.expected_version,
            r.opts
        );
        if r.kind == CREATE && na.0 == Status::Ok {
            handles.push((a_id, b_id));
            versions.push(1);
        } else if let Some(h) = r.handle
            && (na.0 == Status::Ok || na.0 == Status::VersionConflict)
        {
            versions[h] = na.2;
        }
    }
    eprintln!("{steps} steps, {} objects created, outcomes {counts:?}", handles.len());
    assert!(counts.len() >= 8, "the generator reached too few outcomes: {counts:?}");

    // A durable write on both: every earlier write is durable too (C2), so nothing applied-only
    // remains that one engine could keep and the other lose.
    let p = rs.create(TYPE_ID, &create_args(1, 1, b"", b""));
    let b = rs.wait(p);
    let a = cxx.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(1, 1, b"", b""));
    handles.push((a.id, b.id));
    let before = get_all(&mut cxx, &mut rs, &handles);

    cxx.kill();
    drop(rs);
    let copy = TestDir::new("diff-cxx-copy");
    assert!(Command::new("cp").arg("-a").arg(cd.path()).arg(copy.path()).status().unwrap().success());
    let mut cxx = Cxx::start(&bin, cd.path(), &auth);
    let mut rs = Shard::open(rd.path(), &auth.leases()).unwrap();
    let after = get_all(&mut cxx, &mut rs, &handles);
    for (i, ((a0, b0), (a1, b1))) in before.into_iter().zip(after).enumerate() {
        let a0 = norm(a0, true);
        assert_eq!(a0, norm(b0, true), "object {i} before restart");
        assert_eq!(a0, norm(a1, true), "object {i}: the C++ engine's restart changed it");
        assert_eq!(a0, norm(b1, true), "object {i}: the Rust shard's restart changed it");
    }

    // The Rust reader on the C++ engine's own files. Its init checkpoint holds no objects (the
    // part is a bare 4 KiB header), so the WAL alone, from LSN 1, is the whole state.
    let part = copy.path().join("ckpt/0000000000000001/part-000.ckpt");
    assert_eq!(std::fs::metadata(&part).unwrap().len(), 4096, "init checkpoint is not empty");
    let sb = std::fs::read(copy.path().join("superblock.a")).unwrap();
    let uuid: [u8; 16] = sb[24..40].try_into().unwrap();
    let mut objects = HashMap::new();
    let mut bad = None;
    wal::scan(copy.path(), &uuid, |r: &Record| {
        if let Err(e) = replay(&mut objects, r) {
            bad.get_or_insert(e);
        }
    })
    .expect("C++ WAL refused by the Rust reader");
    assert_eq!(bad, None);
    let mut live = 0;
    for &(c, _) in &handles {
        let a = cxx.call(EXEC, 0, OP_GET, c, 0, &[]);
        match objects.get(&c) {
            Some(o) => {
                live += 1;
                assert_eq!((a.status, a.version, &a.result[..]), (Status::Ok, o.version, &o.payload[..]), "{c}");
            }
            None => assert_eq!(a.status, Status::NotFound, "{c}"),
        }
    }
    assert_eq!(objects.len(), live, "the C++ WAL holds objects the C++ engine does not report");
    eprintln!("cross-read: {live} live objects decoded from the C++ WAL");
    cxx.kill();
}

/// A Rust directory with data goes on under C++ with the same witness, and no ID repeats.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn cxx_serves_a_rust_directory_and_repeats_no_id() {
    let _one = ONE.lock();
    let bin = cxx_bin();
    let (w, d) = (TestDir::new("handover-w"), TestDir::new("handover"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&bin, &w.path().join("state"));
    init(d.path(), &auth.leases()).unwrap();
    let mut ids = HashSet::new();
    for _ in 0..2 {
        let mut s = Shard::open(d.path(), &auth.leases()).unwrap();
        for i in 0..50 {
            let p = s.create(TYPE_ID, &create_args(i, 1, b"a@b", b"n"));
            assert!(ids.insert(s.wait(p).id));
        }
    }
    // Another authority, as after a witness lost its state: refused, and by name.
    let other = Authority::start(&bin, &w.path().join("other"));
    match Shard::open(d.path(), &other.leases()) {
        Err(OpenError::Lease(m)) => assert!(m.contains("took blocks from"), "{m}"),
        r => panic!("{:?}", r.map(|_| ())),
    }
    let rust_ids = ids.clone();
    for _ in 0..2 {
        let mut c = Cxx::start(&bin, d.path(), &auth);
        for &id in &rust_ids {
            assert_eq!(c.call(EXEC, 0, OP_GET, id, 0, &[]).status, Status::Ok, "{id} is gone");
        }
        for i in 0..50 {
            let r = c.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(i, 1, b"a@b", b"n"));
            assert_eq!(r.status, Status::Ok);
            assert!(ids.insert(r.id), "{} was minted twice", r.id);
        }
    }
}

/// Two real servers on one directory, both ways round: the second must stop before it changes anything.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_rust_and_a_cxx_server_never_share_a_directory() {
    let _one = ONE.lock();
    let (cxx, rust) = (cxx_bin(), PathBuf::from(env!("CARGO_BIN_EXE_snc_rs_server")));
    let (w, d) = (TestDir::new("exclude-w"), TestDir::new("exclude"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    init(d.path(), &auth.leases()).unwrap();
    for (first, second, why) in [(&rust, &cxx, "is in use by another engine"), (&cxx, &rust, "InUse")] {
        let mut running = Cxx::start(first, d.path(), &auth);
        let before = snapshot(d.path());
        let log = std::fs::File::create(w.path().join("log")).unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut c = Command::new(second);
        c.args(["--shards", "1", "--port", &port.to_string(), "--leases", &format!("127.0.0.1:{}", auth.port)]);
        c.args(["--lease-authority", &auth.id, "--data-dir"]).arg(d.path());
        let mut c = c.stdout(Stdio::null()).stderr(log).spawn().unwrap();
        let start = Instant::now();
        let ended = loop {
            match c.try_wait().unwrap() {
                None if start.elapsed() < Duration::from_secs(10) => std::thread::sleep(Duration::from_millis(20)),
                ended => break ended,
            }
        };
        let _ = c.kill();
        let _ = c.wait();
        let said = std::fs::read_to_string(w.path().join("log")).unwrap();
        assert!(ended.is_some_and(|e| !e.success()) && said.contains(why), "{}: {ended:?} {said}", second.display());
        // A running C++ server checkpoints on its own, so only the Rust one's directory stands still.
        assert!(first == &cxx || before == snapshot(d.path()), "a refused C++ start changed the directory");
        let r = running.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(5, 1, b"a@b", b"n"));
        assert_eq!(r.status, Status::Ok);
    }
}

// ---------------- Duet probes (not part of the PR) ----------------

fn rust_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_snc_rs_server"))
}

/// Starts `bin` on `dir`; Ok(child, port) if it listens within 8 s, else Err(stderr).
fn try_start(bin: &Path, dir: &Path, auth_port: u16, auth_id: &str, log: &Path) -> Result<(Child, u16), String> {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut c = Command::new(bin);
    c.args(["--shards", "1", "--port", &port.to_string(), "--leases", &format!("127.0.0.1:{auth_port}")]);
    c.args(["--lease-authority", auth_id, "--data-dir"]).arg(dir);
    let mut ch = c.stdout(Stdio::null()).stderr(std::fs::File::create(log).unwrap()).spawn().unwrap();
    let start = Instant::now();
    loop {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Ok((ch, port));
        }
        if let Some(st) = ch.try_wait().unwrap() {
            return Err(format!("exit {st:?}: {}", std::fs::read_to_string(log).unwrap_or_default().trim()));
        }
        if start.elapsed() > Duration::from_secs(8) {
            let _ = ch.kill();
            let _ = ch.wait();
            return Err(format!("timeout: {}", std::fs::read_to_string(log).unwrap_or_default().trim()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn stop(mut ch: Child) {
    unsafe_kill(ch.id(), 15);
    let _ = ch.wait();
}

fn unsafe_kill(pid: u32, sig: i32) {
    let _ = Command::new("kill").args([format!("-{sig}"), pid.to_string()]).status();
}

/// superblock.a/.b of a new directory are links to another live space's files.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn duet_linked_superblock_files() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("dl-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for (name, bin) in [("rust", rust_bin()), ("cxx", cxx.clone())] {
        let (a, b) = (TestDir::new("dl-a"), TestDir::new("dl-b"));
        init(a.path(), &auth.leases()).unwrap();
        {
            let mut s = Shard::open(a.path(), &auth.leases()).unwrap();
            let p = s.create(TYPE_ID, &create_args(1, 1, b"a@b", b"n"));
            s.wait(p);
        }
        std::fs::create_dir_all(wal::stream_dir(b.path())).unwrap();
        for n in ["superblock.a", "superblock.b"] {
            std::os::unix::fs::symlink(a.path().join(n), b.path().join(n)).unwrap();
        }
        for n in ["role", "io_fence"] {
            std::fs::copy(a.path().join(n), b.path().join(n)).unwrap();
        }
        let before_a = snapshot(a.path());
        let r = try_start(&bin, b.path(), auth.port, &auth.id, &w.path().join("log"));
        let started = r.is_ok();
        let said = match r {
            Ok((ch, _)) => {
                stop(ch);
                "STARTED".to_string()
            }
            Err(e) => e,
        };
        let a_changed = before_a != snapshot(a.path());
        eprintln!("PROBE linked superblocks, {name}: {said}; other space's files changed: {a_changed}");
        let _ = started;
    }
}

/// A C++ directory with data, then the Rust server.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn duet_cxx_directory_under_rust() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let (w, d) = (TestDir::new("dc-w"), TestDir::new("dc"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let mut ids = Vec::new();
    {
        let mut c = Cxx::start(&cxx, d.path(), &auth);
        for i in 0..40 {
            let r = c.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(i, 1, b"a@b", b"n"));
            ids.push(r.id);
        }
        unsafe_kill(c.child.id(), 15);
        let _ = c.child.wait();
    }
    let mut names: Vec<_> = std::fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    names.sort();
    eprintln!("C++ dir holds {names:?}");
    let before = snapshot(d.path());
    let r = try_start(&rust_bin(), d.path(), auth.port, &auth.id, &w.path().join("log"));
    match r {
        Ok((ch, port)) => {
            stop(ch);
            eprintln!("PROBE C++ dir under Rust: STARTED on {port}");
        }
        Err(e) => eprintln!("PROBE C++ dir under Rust: {e}; unchanged: {}", before == snapshot(d.path())),
    }
}

/// SIGKILL at random moments of Rust starts (init included), then a clean open must hold every created object.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn duet_kill_during_start() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("dk-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let mut rng = Rng(seed());
    let mut bad = 0;
    for round in 0..25 {
        let d = TestDir::new("dk");
        // kill during init of a new directory
        for _ in 0..3 {
            let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            let mut ch = Command::new(rust_bin())
                .args(["--shards", "1", "--port", &port.to_string(), "--leases", &format!("127.0.0.1:{}", auth.port)])
                .args(["--lease-authority", &auth.id, "--data-dir"])
                .arg(d.path())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            std::thread::sleep(Duration::from_micros(rng.below(40_000)));
            let _ = ch.kill();
            let _ = ch.wait();
        }
        let r = try_start(&rust_bin(), d.path(), auth.port, &auth.id, &w.path().join("log"));
        match r {
            Ok((ch, _)) => stop(ch),
            Err(e) => {
                bad += 1;
                let mut names: Vec<_> = walk(d.path());
                names.sort();
                eprintln!("PROBE round {round}: after killed starts, a clean start fails: {e}\n  dir: {names:?}");
            }
        }
    }
    eprintln!("PROBE kill-during-start: {bad} of 25 directories could not start afterwards");
}

fn walk(p: &Path) -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd {
            let e = e.unwrap();
            let len = e.metadata().map(|m| m.len()).unwrap_or(0);
            v.push(format!("{}:{len}", e.path().strip_prefix(p).unwrap().display()));
            if e.file_type().unwrap().is_dir() {
                v.extend(walk(&e.path()).into_iter().map(|s| format!("{}/{s}", e.file_name().to_string_lossy())));
            }
        }
    }
    v
}

/// Codex's two cases at the real-server level, the authority down.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn duet_codex_cases_real_server() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("dx-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    // 1: interrupted init
    let d = TestDir::new("dx1");
    std::fs::create_dir_all(wal::stream_dir(d.path())).unwrap();
    for n in ["superblock.a", "superblock.b"] {
        std::fs::write(d.path().join(n), vec![0; 8192]).unwrap();
    }
    let before = snapshot(d.path());
    let r = try_start(&rust_bin(), d.path(), dead, "7e57", &w.path().join("log"));
    eprintln!("PROBE codex1 real server, no authority: {:?}; unchanged: {}", r.as_ref().err(), before == snapshot(d.path()));
    assert!(r.is_err() && before == snapshot(d.path()));
    // 2: initialized, no WAL file, no io_fence, another authority
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let other = Authority::start(&cxx, &w.path().join("state2"));
    let d = TestDir::new("dx2");
    init(d.path(), &auth.leases()).unwrap();
    std::fs::remove_file(d.path().join("io_fence")).unwrap();
    let before = snapshot(d.path());
    for (port, id) in [(other.port, other.id.clone()), (dead, auth.id.clone())] {
        let r = try_start(&rust_bin(), d.path(), port, &id, &w.path().join("log"));
        eprintln!("PROBE codex2 real server: {:?}; unchanged: {}", r.as_ref().err(), before == snapshot(d.path()));
        assert!(r.is_err() && before == snapshot(d.path()));
    }
}
