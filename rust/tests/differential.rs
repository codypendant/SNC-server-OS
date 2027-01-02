//! Differential test against the C++ engine (the behavioral reference): the same random Account
//! operation sequence goes to `snc_server --shards 1` over its wire protocol (include/snc/wire.h)
//! and to the Rust shard, and every reply is compared; then both restart and their recovered
//! states are compared; then the Rust WAL reader decodes the C++ engine's WAL and must agree too.
//!
//! Needs a built C++ server: SNC_CXX_SERVER=/path/to/snc_server cargo test -- --ignored

mod common;

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use common::cxx::{Authority, cxx_bin};
use common::{Rng, account_records, crc32c, log, seed};
use snc_core::account::*;
use snc_core::testdir::{TestDir, free_ports, snapshot};
use snc_core::wal::{self, BLOCK, RecType, Record};
use snc_core::{
    Durability, ExecOptions, IdMap, Manifest, ObjectId, OpenError, Reply, Shard, Status, hash, init, owner, recover,
    replay,
};

const EXEC: u8 = 1;
const CREATE: u8 = 2;
const DELETE: u8 = 3;
const TOPOLOGY: u8 = 4;
const CLUSTER: u8 = 5;
const INDEX: u8 = 6;
const OPEN: u8 = 7;
const ALLOW_UNDURABLE: u8 = 1;
const APPLIED: u8 = 2;
const SEQUENCED: u8 = 4;
const RESP_DURABLE: u8 = 1;
const RESP_FORWARDED: u8 = 2;
const RESP_REPLAYED: u8 = 4;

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

impl Client {
    fn start(bin: &Path, dir: &Path, auth: &Authority, shards: u16) -> Client {
        Self::start_with(bin, dir, auth, shards, &[])
    }

    /// The admin port follows the shards'. A flag like `SNC_X=1` goes to the environment.
    fn start_with(bin: &Path, dir: &Path, auth: &Authority, shards: u16, flags: &[&str]) -> Client {
        let port = free_ports(shards + 1);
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
            .args(["--admin-port", &(port + shards).to_string()])
            .args(flags.iter().filter(|f| !f.starts_with("SNC_")))
            .envs(flags.iter().filter_map(|f| f.split_once('=')).filter(|(k, _)| k.starts_with("SNC_")))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let connect = |port| loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(c) => {
                    c.set_nodelay(true).unwrap();
                    c.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
                    break c;
                }
                Err(_) if start.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => panic!("{} did not listen on {port}: {e}", bin.display()),
            }
        };
        let conns = (port..port + shards).map(connect).collect();
        connect(port + shards);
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
        let foreign = !matches!(kind, TOPOLOGY | CLUSTER | INDEX | OPEN)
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
            7 => Status::TooLarge,
            13 => Status::ReplayedOld,
            14 => Status::NotOwner,
            20 => Status::SessionExpired,
            s => panic!("C++ status {s} has no Rust counterpart"),
        };
        Reply {
            status,
            app_code: u16::from_le_bytes(h[8..10].try_into().unwrap()),
            version: u64::from_le_bytes(h[40..48].try_into().unwrap()),
            durable: h[5] & RESP_DURABLE != 0,
            replayed: h[5] & RESP_REPLAYED != 0,
            id,
            result,
        }
    }

    /// One deposit to each target in one write; each request's number and status, in order.
    fn burst(&mut self, targets: &[ObjectId]) -> Vec<(u64, u16)> {
        self.pipeline(EXEC, OP_DEPOSIT, targets, &amount_args(1, 1))
    }

    fn pipeline(&mut self, kind: u8, op: u32, targets: &[ObjectId], args: &[u8]) -> Vec<(u64, u16)> {
        let mut f = Vec::new();
        for (i, id) in (0u64..).zip(targets) {
            f.extend_from_slice(&((48 + args.len()) as u32).to_le_bytes());
            f.extend_from_slice(&[kind, 0, 0, 0]);
            f.extend_from_slice(&op.to_le_bytes());
            f.extend_from_slice(&0u32.to_le_bytes());
            f.extend_from_slice(&i.to_le_bytes());
            f.extend_from_slice(&id.to_bytes());
            f.extend_from_slice(&0u64.to_le_bytes());
            f.extend_from_slice(args);
        }
        let conn = &mut self.conns[self.entry];
        conn.write_all(&f).unwrap();
        let mut answers: Vec<_> = targets
            .iter()
            .map(|_| {
                let mut h = [0u8; 48];
                conn.read_exact(&mut h).unwrap();
                let len = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
                conn.read_exact(&mut vec![0u8; len - 48]).unwrap();
                (u64::from_le_bytes(h[16..24].try_into().unwrap()), u16::from_le_bytes([h[6], h[7]]))
            })
            .collect();
        answers.sort();
        answers
    }

    fn admin(&self, line: &str) -> String {
        let port = self.conns[0].peer_addr().unwrap().port() + self.conns.len() as u16;
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(format!("{line}\n").as_bytes()).unwrap();
        let mut reply = String::new();
        s.read_to_string(&mut reply).unwrap();
        assert!(reply.ends_with('\n'), "{line}: {reply:?}");
        reply.trim_end().into()
    }

    fn facts(&self, line: &str) -> Vec<(String, String)> {
        let reply = self.admin(line);
        let all = reply.split(' ').map(|t| t.split_once('=').unwrap_or_else(|| panic!("{line}: {t}")));
        all.map(|(k, v)| (k.into(), v.into())).collect()
    }

    fn fact(&self, line: &str, key: &str) -> u64 {
        self.facts(line).into_iter().find(|f| f.0 == key).unwrap().1.parse().unwrap()
    }

    /// Waits until no transfer of theirs is under way.
    fn settle(&mut self, ids: &[ObjectId]) {
        let begun = Instant::now();
        for &id in ids {
            while self.call(EXEC, ALLOW_UNDURABLE, OP_GET, id, 0, &[]).result.get(36..40).is_some_and(|n| n != [0; 4]) {
                assert!(begun.elapsed() < Duration::from_secs(20), "{id} has a transfer under way");
                std::thread::yield_now();
            }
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

/// The arguments of a sequenced request.
fn numbered(session: ObjectId, n: u64, args: &[u8]) -> Vec<u8> {
    [&session.to_bytes()[..], &n.to_le_bytes(), args].concat()
}

/// One generated request, applied to both engines.
#[derive(Clone)]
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

/// Keys of the index that several accounts have.
const SHARED: [&[u8]; 4] = [b"a", b"a@b", &[0; 7], &[b'x'; 64]];

fn email(rng: &mut Rng) -> Vec<u8> {
    if rng.chance(50) {
        return SHARED[rng.below(4) as usize].to_vec();
    }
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

type Answer = (Status, u16, u64, Option<bool>, Vec<u8>, bool, bool);

fn norm(mut r: Reply, waited: bool) -> Answer {
    if r.status != Status::Ok {
        r.result.clear();
    }
    (r.status, r.app_code, r.version, waited.then_some(r.durable), r.result, r.id.is_null(), r.replayed)
}

fn get_all(cxx: &mut Client, rs: &mut Shard, handles: &[(ObjectId, ObjectId)]) -> Vec<(Reply, Reply)> {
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
    let mut cxx = Client::start(&bin, cd.path(), &auth, 1);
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
    let mut cxx = Client::start(&bin, cd.path(), &auth, 1);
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
    let mut objects = IdMap::default();
    let mut bad = None;
    wal::scan(copy.path(), 0, &uuid, 1, |r: &Record| {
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
    let mut large = std::collections::HashMap::new();
    let applied = ExecOptions { durability: Durability::Applied, ..Default::default() };
    for _ in 0..2 {
        let mut s = Shard::open(d.path(), &auth.leases()).unwrap();
        for i in 0..50 {
            let p = s.create(TYPE_ID, &create_args(i, 1, b"a@b", b"n"));
            assert!(ids.insert(s.wait(p).id));
        }
        // 5.9 MiB that wait together.
        let id = *ids.iter().next().unwrap();
        for _ in 0..24_000 {
            let _ = s.execute(id, OP_DEPOSIT, &amount_args(1, 1), applied);
        }
        s.commit();
        *large.entry(id).or_insert(0) += 24_000;
        if ids.len() == 50 {
            // C++ refuses such a leftover; the next start of this engine removes it.
            std::fs::create_dir_all(d.path().join("wal/s001")).unwrap();
        }
    }
    assert!(!d.path().join("wal/s001").exists());
    // Another authority, as after a witness lost its state: refused, and by name.
    let other = Authority::start(&bin, &w.path().join("other"));
    match Shard::open(d.path(), &other.leases()) {
        Err(OpenError::Lease(m)) => assert!(m.contains("took blocks from"), "{m}"),
        r => panic!("{:?}", r.map(|_| ())),
    }
    let rust_ids = ids.clone();
    for _ in 0..2 {
        let mut c = Client::start(&bin, d.path(), &auth, 1);
        for &id in &rust_ids {
            let r = c.call(EXEC, 0, OP_GET, id, 0, &[]);
            assert_eq!((r.status, r.version), (Status::Ok, 1 + large.get(&id).unwrap_or(&0)), "{id}");
        }
        for i in 0..50 {
            let r = c.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(i, 1, b"a@b", b"n"));
            assert_eq!(r.status, Status::Ok);
            assert!(ids.insert(r.id), "{} was minted twice", r.id);
        }
    }
}

/// A session of one shard in both engines, C++ first.
struct Numbered {
    ids: [ObjectId; 2],
    last: u64,
    /// The last request that ran, its targets, and what it answered.
    ran: Option<(Req, [ObjectId; 2], Answer)>,
}

impl Numbered {
    /// Sends the last request again to the engine that made ID number `which`. It is answered as the first time wherever
    /// the session and the object are still in one shard.
    fn again(&self, e: &mut Client, which: usize) {
        let (q, targets, first) = self.ran.as_ref().expect("no request ran");
        let (session, target, shards) = (self.ids[which], targets[which], e.conns.len() as u16);
        let home = usize::from(owner(if target.is_null() { session } else { target }, shards));
        e.entry = home;
        let args = numbered(session, self.last, &q.args);
        let a = norm(e.call(q.kind, SEQUENCED | flags(&q.opts), q.op, target, q.expected_version, &args), true);
        if usize::from(owner(session, shards)) == home {
            assert_eq!(a, (Status::Ok, 0, first.2, Some(true), Vec::new(), false, true));
        } else {
            assert_eq!(a.0, Status::SessionExpired);
        }
    }
}

/// The same requests to both, each through any shard's port, and then every object. In `memory` the durable flag never
/// depends on timing. Returns the IDs C++ and Rust gave the objects, what a read of each answers, and the sessions.
fn compare(
    c: &mut Client,
    r: &mut Client,
    shards: u16,
    memory: bool,
    rng: &mut Rng,
) -> (Vec<ObjectId>, Vec<ObjectId>, Vec<Answer>, Vec<Numbered>) {
    let mut sessions = Vec::new();
    let mut seen: HashMap<(Status, bool), u64> = HashMap::new();
    for s in 0..shards.into() {
        (c.entry, r.entry) = (s, s);
        for kind in [TOPOLOGY, CLUSTER] {
            let ask = |e: &mut Client| e.call(kind, 0, 0, ObjectId::NULL, 0, &[]).result;
            assert!(ask(c) == ask(r), "kind {kind} at shard {s} of {shards}");
        }
        let [a, b] = [&mut *c, &mut *r].map(|e| e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]));
        sessions.push(Numbered { ids: [a.id, b.id], last: 0, ran: None });
        assert_eq!(norm(a, true), norm(b, true));
    }
    let mut handles: Vec<(ObjectId, ObjectId)> = Vec::new();
    let mut versions: Vec<u64> = Vec::new();
    let missing = (ObjectId::new(0xdead, 1), ObjectId::new(0xdead, 1));
    let (mut looked, mut found) = (0, 0);
    for step in 0..3000 {
        if rng.chance(10) {
            c.entry = rng.below(shards.into()) as usize;
            r.entry = c.entry;
            let (cids, rids): (Vec<_>, Vec<_>) = handles.iter().copied().unzip();
            let key = if rng.chance(90) { SHARED[rng.below(4) as usize].to_vec() } else { email(rng) };
            let [a, b] = [find(c, &cids, &key, 4096), find(r, &rids, &key, 4096)];
            assert_eq!(a, b, "{shards} shards, step {step}: key {key:?}");
            // With less room, that many of them: which is up to the engine.
            let max = 1 + rng.below(20) as u32;
            let [few, less] = [find(c, &cids, &key, max), find(r, &rids, &key, max)];
            assert_eq!([few.len(), less.len()], [a.len().min(max as usize); 2]);
            assert!(less.iter().all(|i| a.contains(i)));
            (looked, found) = (looked + 1, found + a.len());
        }
        let mut q = generate(rng, handles.len(), &versions);
        let near = q.kind == CREATE && !handles.is_empty() && rng.chance(20);
        let (mut ct, mut rt) = match q.handle {
            Some(h) => handles[h],
            None if near => handles[rng.below(handles.len() as u64) as usize],
            None if q.kind == CREATE => (ObjectId::NULL, ObjectId::NULL),
            None => missing,
        };
        c.entry = rng.below(shards.into()) as usize;
        r.entry = c.entry;
        let mut args = [&q.args; 2].map(Vec::clone);
        let mut sent = flags(&q.opts);
        let mut n = 0;
        if rng.chance(40) {
            if !ct.is_null() && !rng.chance(3) {
                c.entry = owner(ct, shards).into();
                r.entry = c.entry;
            }
            let s = &sessions[(c.entry + usize::from(rng.chance(3))) % usize::from(shards)];
            n = match rng.below(20) {
                0 => rng.below(s.last + 1),
                1..=5 => s.last,
                6 => s.last + 1 + rng.below(1 << 40),
                _ => s.last + 1,
            };
            if n == s.last
                && rng.chance(70)
                && let Some((again, targets, _)) = &s.ran
            {
                q = again.clone();
                [ct, rt] = *targets;
            }
            args = if rng.chance(3) { [missing.0; 2] } else { s.ids }.map(|id| numbered(id, n, &q.args));
            sent |= SEQUENCED;
        }
        let a = c.call(q.kind, sent, q.op, ct, q.expected_version, &args[0]);
        let b = r.call(q.kind, sent, q.op, rt, q.expected_version, &args[1]);
        let ids = (a.id, b.id);
        let new = a.status == Status::Ok && !a.replayed;
        let created = q.kind == CREATE && new;
        *seen.entry((a.status, a.replayed)).or_default() += 1;
        let wait = memory || a.status == Status::Ok && waited(&q);
        let (a, b) = (norm(a, wait), norm(b, wait));
        assert_eq!(a, b, "{shards} shards, step {step}: kind {} op {}, number {n}, {:?}", q.kind, q.op, q.opts);
        if new && sent & SEQUENCED != 0 && (q.kind == CREATE || q.kind == EXEC && mutates(&q)) {
            (sessions[c.entry].last, sessions[c.entry].ran) = (n, Some((q.clone(), [ct, rt], a.clone())));
        }
        if created {
            if near {
                assert_eq!((ids.0.slot(), ids.1.slot()), (ct.slot(), rt.slot()));
            } else {
                assert_eq!(usize::from(owner(ids.1, shards)), r.entry); // minted where it was asked for
            }
            handles.push(ids);
            versions.push(1);
        } else if let Some(h) = q.handle
            && (new || a.0 == Status::VersionConflict)
        {
            versions[h] = a.2;
        }
    }
    eprintln!("{shards} shards: {seen:?}");
    for (status, replayed) in
        [(Status::Ok, true), (Status::ReplayedOld, true), (Status::NotOwner, false), (Status::SessionExpired, false)]
    {
        assert!(seen.contains_key(&(status, replayed)) || shards == 1 && status == Status::NotOwner, "{status:?}");
    }
    assert!(looked > 200 && found > 1000, "{looked} {found}");
    // Every shard writes once more, so nothing applied-only remains that one engine could keep (C2).
    for s in 0..shards.into() {
        (c.entry, r.entry) = (s, s);
        let new = |e: &mut Client| e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(1, 1, b"", b"")).id;
        handles.push((new(c), new(r)));
    }
    let (cids, rids): (Vec<_>, Vec<_>) = handles.into_iter().unzip();
    let want = all(c, &cids);
    assert_eq!(all(r, &rids), want);
    assert_eq!(index(c, &cids), index(r, &rids));
    (cids, rids, want, sessions)
}

/// Which of `ids` a lookup names, in their order; and how many it may name.
fn find(e: &mut Client, ids: &[ObjectId], key: &[u8], max: u32) -> Vec<usize> {
    let args = [&max.to_le_bytes()[..], &[0; 4], key].concat();
    let r = e.call(INDEX, 0, EMAIL_INDEX, ObjectId::NULL, 0, &args);
    assert_eq!((r.status, r.version, r.durable, r.replayed), (Status::Ok, 0, false, false));
    let mut named: Vec<usize> = r
        .result
        .as_chunks::<16>()
        .0
        .iter()
        .map(|id| ids.iter().position(|i| i.to_bytes() == *id).expect("not one of ours"))
        .collect();
    named.sort();
    named.dedup();
    assert_eq!(named.len() * 16, r.result.len(), "an object twice");
    named
}

/// Every shared key, asked of every shard.
fn index(e: &mut Client, ids: &[ObjectId]) -> Vec<Vec<usize>> {
    let mut keys = SHARED.to_vec();
    keys.push(b"");
    let shards = e.conns.len();
    let ask = |entry| {
        e.entry = entry;
        keys.iter().map(|k| find(e, ids, k, 4096)).collect::<Vec<_>>()
    };
    let mut each: Vec<_> = (0..shards).map(ask).collect();
    each.dedup();
    assert_eq!(each.len(), 1, "the shards do not agree");
    each.pop().unwrap()
}

fn all(e: &mut Client, ids: &[ObjectId]) -> Vec<Answer> {
    ids.iter().map(|&id| norm(e.call(EXEC, 0, OP_GET, id, 0, &[]), true)).collect()
}

/// Both servers with several shards, asked through any shard's port. Then each engine restarts on its own directory,
/// and both in turn go on from Rust's, also with another number of shards.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn several_shards_answer_as_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let rust = Path::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    let mut rng = Rng(seed());
    for shards in [2, 3, 4] {
        let (w, cd, rd) = (TestDir::new("shards-w"), TestDir::new("shards-cxx"), TestDir::new("shards-rs"));
        std::fs::create_dir_all(w.path()).unwrap();
        let auth = Authority::start(&cxx, &w.path().join("state"));
        let mut c = Client::start(&cxx, cd.path(), &auth, shards);
        let mut r = Client::start(rust, rd.path(), &auth, shards);
        let (cids, rids, want, sessions) = compare(&mut c, &mut r, shards, false, &mut rng);
        drop((c, r));
        let mut by_key = None;
        for (which, bin, dir, ids) in [(0, &*cxx, cd.path(), &cids), (1, rust, rd.path(), &rids)] {
            let mut e = Client::start(bin, dir, &auth, shards);
            sessions.iter().for_each(|s| s.again(&mut e, which));
            assert_eq!(all(&mut e, ids), want);
            assert_eq!(*by_key.get_or_insert_with(|| index(&mut e, ids)), index(&mut e, ids));
        }
        let mut seen: HashSet<ObjectId> = rids.iter().copied().collect();
        let mut refusals = None;
        for (bin, shards) in
            [(&*cxx, shards), (rust, 1), (&cxx, 4), (rust, 2), (rust, 4), (&cxx, 1), (&cxx, 3), (rust, 3)]
        {
            let mut c = Client::start(bin, rd.path(), &auth, shards);
            sessions.iter().for_each(|s| s.again(&mut c, 1));
            assert_eq!(all(&mut c, &rids), want, "{} with {shards} shards on Rust's directory", bin.display());
            assert_eq!(*by_key.as_ref().unwrap(), index(&mut c, &rids));
            let refused: Vec<Answer> = rids
                .iter()
                .take(40)
                .flat_map(|&id| {
                    [(EXEC, OP_GET, 99), (EXEC, 9999, 0), (EXEC, OP_DEPOSIT, 0), (DELETE, 0, 99)].map(|r| (id, r))
                })
                .map(|(id, (kind, op, version))| norm(c.call(kind, 0, op, id, version, &[]), true))
                .collect();
            let as_before = refusals.get_or_insert_with(|| refused.clone());
            assert!(refused == *as_before, "{} with {shards} shards", bin.display());
            for i in 0..50 {
                c.entry = i % usize::from(shards);
                let id = c.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(1, 1, b"", b"")).id;
                assert!(seen.insert(id), "{id} was minted twice");
            }
        }
    }
}

/// Without --data-dir: also the durable flag of every answer, refusals included.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn in_memory_it_answers_as_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let rust = Path::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    let w = TestDir::new("memory-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let none = Path::new("");
    let mut seen = HashSet::new();
    for shards in [1, 3] {
        let mut c = Client::start(&cxx, none, &auth, shards);
        let mut r = Client::start(rust, none, &auth, shards);
        let (cids, rids, ..) = compare(&mut c, &mut r, shards, true, &mut Rng(seed()));
        assert!(cids.iter().chain(&rids).all(|id| seen.insert(*id)), "an ID was minted twice");
        drop((c, r));
        for (bin, ids) in [(&*cxx, cids), (rust, rids)] {
            let mut e = Client::start(bin, none, &auth, shards);
            assert!(all(&mut e, &ids).iter().all(|a| a.0 == Status::NotFound));
        }
    }
}

/// The raw answer to one frame on a connection of its own, the ID given as what it is; empty once closed.
fn raw(e: &Client, entry: usize, frame: &[u8]) -> Vec<u8> {
    let mut c = TcpStream::connect(e.conns[entry].peer_addr().unwrap()).unwrap();
    c.write_all(frame).unwrap();
    c.shutdown(std::net::Shutdown::Write).unwrap();
    let mut got = Vec::new();
    let _ = c.read_to_end(&mut got);
    if got.len() >= 48 {
        let id = &got[24..40];
        let what = if id == [0; 16] { b'0' } else { 1 + u8::from(id == &frame[24..40]) };
        got[24..40].fill(what);
    }
    got
}

/// Waits until no transfer of theirs is under way.
fn settle_raw(e: &Client, ids: &[ObjectId]) {
    let begun = Instant::now();
    for &id in ids {
        while raw(e, 0, &exec(OP_GET, id, &[]))[48 + 36..48 + 40] != [0; 4] {
            assert!(begun.elapsed() < Duration::from_secs(20), "{id} has a transfer under way");
        }
    }
}

/// Every kind, flag and operation in turn, for an object of the shard asked, one of another shard, one that is not
/// there, the null ID and a session, with arguments that fit, too few and too many: the same bytes come back.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn every_frame_is_answered_as_by_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let (w, none) = (TestDir::new("frames-w"), Path::new(""));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let engines = [&*cxx, Path::new(env!("CARGO_BIN_EXE_snc_rs_server"))].map(|bin| {
        let mut e = Client::start(bin, none, &auth, 2);
        let ids = [0, 1].map(|s| {
            e.entry = s;
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(1000, 1, b"", b"")).id
        });
        let sessions = [0, 1].map(|s| {
            e.entry = s;
            e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id
        });
        (e, [ids[0], ids[1], sessions[0], sessions[1], ObjectId::new(5, 5), ObjectId::NULL])
    });
    let create = create_args(9, 9, b"a", b"b");
    let amount = amount_args(3, 3);
    let args: [&[u8]; 5] = [&[], &[7], &amount, &create, &[7; 65536]];
    // Not compared: an object of type 2, which only a cluster has.
    let ops = [0, 1, 2, 255, 256, 257, 1001, 1002, 1003, 1004, 1005, 1006, 1007, 1009, 1010, 1011, 1012, 1013, 1099];
    let ask = |entry: usize, target: usize, kind: u8, flags: u8, op: u32, expected: u64, seq, args: &[u8]| {
        let answers = engines.each_ref().map(|(e, ids)| {
            let mut args = args.to_vec();
            if op == OP_TRANSFER && args.len() == TRANSFER_ARGS_LEN {
                let to = ids[usize::from(args[0])];
                args[..16].copy_from_slice(&to.to_bytes());
            }
            if let Some((session, n)) = seq {
                args = numbered(ids[session], n, &args);
            }
            let mut f = ((48 + args.len()) as u32).to_le_bytes().to_vec();
            f.extend_from_slice(&[kind, flags, 9, 9]); // the reserved fields are not looked at
            f.extend_from_slice(&op.to_le_bytes());
            f.extend_from_slice(&[9; 4]);
            f.extend_from_slice(&77u64.to_le_bytes());
            f.extend_from_slice(&ids[target].to_bytes());
            f.extend_from_slice(&expected.to_le_bytes());
            f.extend_from_slice(&args);
            raw(e, entry, &f)
        });
        assert_eq!(
            answers[0],
            answers[1],
            "kind {kind} flags {flags} op {op} expected {expected} at shard {entry}, \
                                            target {target}, session and number {seq:?}, {} bytes",
            args.len()
        );
        answers[0].get(5..7).map(|b| (b[0], b[1]))
    };
    let same = |entry, target, kind, flags, op, expected, args: &[u8]| {
        ask(entry, target, kind, flags, op, expected, None, args);
    };
    let mut transfers = [None, Some((2, 1)), Some((3, 1))].map(|seq| (seq, HashSet::new()));
    for (seq, seen) in &mut transfers {
        for (i, amount) in [1, 0, -1, 1 << 40, i64::MAX].into_iter().enumerate() {
            for (to, target) in (0..36).map(|i| (i as u8 / 6, i % 6)) {
                for (entry, flags) in [(0usize, 0), (1, 1), (0, 2), (1, 0)] {
                    let mut args = transfer_args(ObjectId::NULL, amount, 7);
                    args[0] = to;
                    let flags = if seq.is_some() { flags | SEQUENCED } else { flags };
                    let expected = if i == 1 && to > 3 { 1 << 40 } else { 0 };
                    seen.insert(ask(entry, target, EXEC, flags, OP_TRANSFER, expected, *seq, &args));
                    for (e, ids) in &engines {
                        settle_raw(e, &ids[..2]);
                    }
                    if let Some((_, n)) = seq {
                        *n += 1;
                    }
                }
            }
        }
    }
    let mut n = transfers[1].0.unwrap().1.max(transfers[2].0.unwrap().1);
    assert!(transfers.iter().all(|(_, seen)| seen.len() >= 5), "{transfers:?}");
    let mut seen = HashSet::new();
    for (entry, session) in (0..12).map(|i| (i % 2, i / 2)) {
        for target in 0..6 {
            for (kind, op, args) in [
                (EXEC, OP_DEPOSIT, &amount[..]),
                (EXEC, OP_GET, &[]),
                (EXEC, 9999, &[]),
                (EXEC, OP_CREDIT, &amount),
                (CREATE, TYPE_ID, &create),
                (CREATE, 1, &[]),
                (CREATE, 9999, &[]),
                (OPEN, 0, &[]),
            ] {
                for n in [n + 1, n + 1, n, 0, n + 3] {
                    seen.insert(ask(entry, target, kind, SEQUENCED, op, 0, Some((session, n)), args));
                }
                seen.insert(ask(entry, target, kind, SEQUENCED, op, 1 << 40, Some((session, n + 3)), args));
                seen.insert(ask(
                    entry,
                    [2, 3, 0, 1, 5, 4][target],
                    kind,
                    SEQUENCED,
                    op,
                    0,
                    Some((session, n + 3)),
                    args,
                ));
                n += 4;
            }
        }
    }
    assert!(seen.len() >= 11, "{seen:?}");
    for (target, session) in (0..36).map(|i| (i % 6, i / 6)) {
        ask(1, target, DELETE, SEQUENCED, 0, 7, Some((session, n)), &[]);
    }
    let mut key = vec![0; 8 + 257];
    for max in [0u32, 1, 2, 4096, 4097, u32::MAX] {
        for reserved in [0, 1, 255] {
            key[..4].copy_from_slice(&max.to_le_bytes());
            key[7] = reserved;
            for len in [0, 1, 7, 8, 9, 8 + 256, 8 + 257] {
                for index in [EMAIL_INDEX, 0, 2, 0x8000_0001, 0x8000_0002] {
                    for flags in [0, 1, 2, 4, 128] {
                        same(max as usize % 2, 0, INDEX, flags, index, 0, &key[..len]);
                    }
                }
            }
        }
    }
    for entry in [0, 1] {
        for target in 0..6 {
            for a in args {
                for op in ops {
                    same(entry, target, CREATE, 0, op, 0, a);
                    same(entry, target, EXEC, 0, op, 0, a);
                }
                for flag in [0, 1, 3, 4, 5, 6, 7] {
                    same(entry, target, EXEC, 1 << flag, OP_DEPOSIT, 0, a);
                    same(entry, target, EXEC, 1 << flag, OP_GET, 0, a);
                    same(entry, target, CREATE, 1 << flag, TYPE_ID, 0, a);
                    same(entry, target, DELETE, 1 << flag, 0, 0, a);
                }
                for expected in [1, 1 << 40, u64::MAX] {
                    same(entry, target, EXEC, 0, OP_GET_BALANCE, expected, a);
                    same(entry, target, DELETE, 0, 0, expected, a);
                }
                for kind in [0, 4, 5, 6, 7, 8, 9, 16, 17, 127, 128, 255] {
                    same(entry, target, kind, 0, 3, 0, a);
                }
            }
        }
    }
}

/// What of `GAUGES` both engines count, and so has one right value.
const COUNTED: &[&str] = &[
    "refused_waiter",
    "refused_wal_buffer",
    "refused_ring",
    "refused_pending",
    "gather_overloaded",
    "index_pending",
    "waiters_now",
    "waiters_peak",
    "waiter_bytes_now",
    "waiter_bytes_peak",
    "wal_present",
    "wal_direct",
    "wal_active_bytes_now",
    "wal_active_bytes_peak",
    "wal_buffer_cap_bytes",
    "wal_next_lsn",
    "wal_durable_lsn",
    "wal_undurable",
    "wal_flush_since_ns",
    "pending_now",
    "pending_peak",
    "wal_flush_age_ms",
    "consistent",
];

fn same_gauges<T>(both: &[(Client, T); 2], line: &str) {
    let [c, r] = both.each_ref().map(|(e, _)| e.facts(line));
    assert!(c.iter().map(|f| &f.0).eq(r.iter().map(|f| &f.0)), "{line}");
    for (c, r) in c.iter().zip(&r) {
        if c.0.split_once('.').is_some_and(|(_, name)| COUNTED.contains(&name)) {
            assert_eq!(c, r, "{line}");
        }
    }
}

/// What a checkpoint of the same objects says on both, once it is over: everything but times and how often it was taken.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_checkpoint_is_reported_as_the_cxx_engine_reports_it() {
    const SAME: &str = "objects bytes_issued bytes_written walk_total walk_done chunks writes_inflight \
        writes_inflight_peak buf_bytes buf_bytes_peak last_result phase phase_name mode pressure age_state past_target \
        past_target_count degraded_count pacing walk_budget_ns target_ms max_age_ms io_dsync window window_full \
        window_full_steps final_pending sync_writes sync_writes_total sync_tokens sync_state";
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("ckpt-said");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let flags =
        "--checkpoint-s 0.5 --ckpt-window 3 --ckpt-sync-tokens 1 --ckpt-target-ms 40000 --ckpt-max-age-ms 50000";
    let flags: Vec<&str> = flags.split(' ').collect();
    let [c, r] = [(&*cxx, "c"), (Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), "r")].map(|(bin, name)| {
        let mut e = Client::start_with(bin, &w.path().join(name), &auth, 2, &flags);
        for i in 0..40 {
            e.entry = i % 2;
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(i as i64, 1, b"a@b", b"n"));
        }
        let begun = e.fact("GAUGES", "ckpt_seq");
        while e.fact("HEALTH", "ckpt_done") < begun + 2 || e.fact("GAUGES", "s0.ckpt_age_ms") != 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(20)); // the last values are published
        let of = |line: &str, name: &str| {
            let mut all = e.facts(line).into_iter();
            all.find(|f| f.0 == name).unwrap_or_else(|| panic!("{name}")).1
        };
        let mut said: Vec<(String, String)> = Vec::new();
        for s in 0..2 {
            let mine = SAME.split_whitespace().map(|n| format!("s{s}.ckpt_{n}"));
            let more = ["committed_start_lsn", "wal_replay_records", "wal_next_lsn"].map(|n| format!("s{s}.{n}"));
            said.extend(mine.chain(more).map(|n| (of("GAUGES", &n), n)));
        }
        let whole = ["ckpt", "sync_tokens_k", "sync_tokens_active", "sync_tokens_waiting", "syncs_inflight_peak"];
        said.extend(whole.map(|n| (of("GAUGES", n), n.into())));
        let health = "ckpt ckpt_age_ms ckpt_state ckpt_past_target ckpt_catchup ckpt_io ckpt_sync_writes ckpt_sync_k \
            ckpt_sync_active ckpt_sync_waiting ckpt_slow_sync";
        said.extend(health.split_whitespace().map(|n| (of("HEALTH", n), n.into())));
        for (a, b) in [("requests", "grants"), ("grants", "releases")] {
            assert_eq!(of("GAUGES", &format!("sync_tokens_{a}")), of("GAUGES", &format!("sync_tokens_{b}")), "{name}");
        }
        said
    });
    assert_eq!(c, r);
}

/// A checkpoint past its target and its maximum age, unpaced.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_late_checkpoint_is_counted_as_the_cxx_engine_counts_it() {
    const OBJECTS: usize = 5_000;
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("late");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let flags = "--checkpoint-s 0.2 --ckpt-pacing off --ckpt-target-ms 1 --ckpt-max-age-ms 1";
    let flags: Vec<&str> = flags.split(' ').collect();
    for (bin, name) in [(&*cxx, "c"), (Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), "r")] {
        let mut e = Client::start_with(bin, &w.path().join(name), &auth, 1, &flags);
        for _ in 0..OBJECTS / 500 {
            let made = e.pipeline(CREATE, TYPE_ID, &[ObjectId::NULL; 500], &create_args(1, 1, b"a@b", b"n"));
            assert!(made.iter().all(|m| m.1 == 0), "{made:?}");
        }
        let begun = Instant::now();
        let mut seen = [0; 3];
        // Long enough to look into some checkpoints: a budget that is not applied is not shown.
        while seen[0].min(seen[1]) == 0 || seen[2] != OBJECTS as u64 || begun.elapsed() < Duration::from_secs(1) {
            let g: HashMap<_, _> = e.facts("GAUGES").into_iter().collect();
            let ckpt = |n: &str| g[&format!("s0.ckpt_{n}")].parse::<u64>().unwrap();
            assert_eq!(["pacing", "walk_budget_ns", "mode"].map(ckpt), [0; 3], "{name}");
            let late = ["past_target_count", "degraded_count", "objects"].map(ckpt);
            seen.iter_mut().zip(late).for_each(|(s, n)| *s = n.max(*s));
            assert!(begun.elapsed() < Duration::from_secs(30), "{name}: {seen:?}");
        }
    }
}

/// Both show the same phases of a checkpoint, and the walk catching up when it is late. (`snapshot` begins and ends
/// within one turn of either server.)
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn the_phases_of_a_checkpoint_are_shown_as_the_cxx_engine_shows_them() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("phases");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let flags = ["--checkpoint-s", "0.05", "--ckpt-target-ms", "1", "--ckpt-max-age-ms", "1"];
    for (bin, name) in [(&*cxx, "c"), (Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), "r")] {
        let mut e = Client::start_with(bin, &w.path().join(name), &auth, 1, &flags);
        for _ in 0..10 {
            let made = e.pipeline(CREATE, TYPE_ID, &[ObjectId::NULL; 500], &create_args(1, 1, b"a@b", b"n"));
            assert!(made.iter().all(|m| m.1 == 0), "{made:?}");
        }
        let mut wanted: HashSet<_> = [
            ("ckpt", "shards"),
            ("ckpt", "commit"),
            ("ckpt", "reclaim"),
            ("s0.ckpt_phase_name", "walk"),
            ("s0.ckpt_phase_name", "drain"),
            ("s0.ckpt_phase_name", "sync"),
            ("s0.ckpt_mode", "1"),
        ]
        .into();
        let begun = Instant::now();
        while !wanted.is_empty() {
            let g: HashMap<_, _> = e.facts("GAUGES").into_iter().collect();
            wanted.retain(|(k, v)| g[*k] != *v);
            let numbered = ["idle", "snapshot", "walk", "drain", "durable_wait", "sync"];
            assert_eq!(numbered[g["s0.ckpt_phase"].parse::<usize>().unwrap()], g["s0.ckpt_phase_name"], "{name}");
            assert!(begun.elapsed() < Duration::from_secs(40), "{name} never showed {wanted:?}");
        }
    }
}

/// A script that starts `bin` with rust/tests/`source` preloaded, and the file STEP beside it named to it.
fn preloaded(dir: &Path, source: &str, bin: &Path) -> std::path::PathBuf {
    let sh = dir.join(bin.file_name().unwrap()).with_extension("sh");
    let so = sh.with_extension("so");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(source);
    assert!(Command::new("cc").args(["-shared", "-fPIC", "-o"]).arg(&so).arg(source).status().unwrap().success());
    let [step, so, bin] = [&sh.with_extension("step"), &so, bin].map(|p| p.display().to_string());
    std::fs::write(&sh, format!("#!/bin/sh\nSTEP={step} LD_PRELOAD={so} exec {bin} \"$@\"\n")).unwrap();
    std::fs::set_permissions(&sh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    sh
}

/// What the admin port says of checkpoints that are under way, take turns to sync, or are late.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_busy_checkpoint_is_shown_as_the_cxx_engine_shows_it() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("busy-ckpt");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for bin in [&*cxx, Path::new(RUST)] {
        let name = bin.display();
        let slow = preloaded(w.path(), "slow_sync.c", bin);
        for (round, (flags, wanted)) in [
            (
                "--ckpt-window 2 --ckpt-target-ms 20000 --ckpt-max-age-ms 30000",
                "GAUGES.sync_tokens_active=1 GAUGES.sync_tokens_waiting=1 GAUGES.syncs_inflight=1 \
                 GAUGES.sync_tokens_active_peak=1 GAUGES.syncs_inflight_peak=1 GAUGES.s1.ckpt_sync_state=1 \
                 GAUGES.s1.ckpt_sync_state=2 GAUGES.s1.ckpt_buf_bytes=1114112 HEALTH.ckpt=shards \
                 HEALTH.ckpt=commit HEALTH.ckpt=reclaim HEALTH.ckpt_state=ok HEALTH.ckpt_sync_active=1 \
                 HEALTH.ckpt_sync_waiting=1 HEALTH.ckpt_slow_shard=0 HEALTH.ckpt_slow_shard=1 \
                 HEALTH.ckpt_slow_phase=walk HEALTH.ckpt_slow_phase=drain HEALTH.ckpt_slow_phase=sync \
                 HEALTH.ckpt_slow_phase=durable_wait GAUGES.s1.ckpt_phase_name=durable_wait GAUGES.s1.ckpt_walk_budget_ns \
                 HEALTH.ckpt_slow_sync=none HEALTH.ckpt_slow_sync=token HEALTH.ckpt_slow_sync=syncing \
                 RESOURCES.ckpt_running=1",
            ),
            (
                "--ckpt-window 2 --ckpt-target-ms 1 --ckpt-max-age-ms 20",
                "GAUGES.s1.ckpt_pressure=1 GAUGES.s1.ckpt_past_target=1 GAUGES.s1.ckpt_catchup_steps HEALTH.ckpt_state=warn \
                 HEALTH.ckpt_state=degraded HEALTH.ckpt_past_target=1 HEALTH.ckpt_catchup=1",
            ),
            // Two buffers of 1 MiB (3,972 accounts) and a short one, of which one may be on its way. Each turn walks until the window stops it.
            ("--ckpt-window 1 --ckpt-walk-min-us 20000 --ckpt-walk-max-us 20000 --ckpt-walk-ceiling-us 20000", "GAUGES.s1.ckpt_window_full=1 GAUGES.s1.ckpt_final_pending=1 \
                 GAUGES.s1.ckpt_walk_budget_ns=20000000"),
        ]
        .into_iter()
        .enumerate()
        {
            let flags: Vec<_> = "--checkpoint-s 0.02 --ckpt-sync-tokens 1".split(' ').chain(flags.split(' ')).collect();
            let dir = w.path().join(bin.file_name().unwrap()).with_extension(round.to_string());
            let mut e = Client::start_with(&slow, &dir, &auth, 2, &flags);
            let late = round == 1;
            for i in 0..[1000, 5000, 8050][round] / 50 * 2 {
                e.entry = i % 2;
                let made = e.pipeline(CREATE, TYPE_ID, &[ObjectId::NULL; 50], &create_args(1, 1, b"a@b", b"n"));
                assert!(made.iter().all(|m| m.1 == 0), "{made:?}");
            }
            let mut wanted: HashSet<_> = wanted.split_whitespace().collect();
            let begun = Instant::now();
            e.entry = 1;
            while !wanted.is_empty() {
                if late {
                    e.pipeline(CREATE, TYPE_ID, &[ObjectId::NULL; 10], &create_args(1, 1, b"a@b", b"n"));
                }
                for line in ["GAUGES", "HEALTH", "RESOURCES"] {
                    let facts: HashMap<_, _> = e.facts(line).into_iter().map(|(k, v)| (format!("{line}.{k}"), v)).collect();
                    wanted.retain(|w| match w.split_once('=') {
                        Some((k, v)) => facts.get(k).is_none_or(|is| is != v),
                        None => facts.get(*w).is_none_or(|is| is == "0"),
                    });
                }
                assert!(begun.elapsed() < Duration::from_secs(300), "{name} never showed {wanted:?}");
            }
            // Each checkpoint takes each shard's token once, and gives it back.
            let g: HashMap<_, _> = e.facts("GAUGES").into_iter().collect();
            let of = |n: &str| g[n].parse::<u64>().unwrap();
            let [asked, given, back] = ["requests", "grants", "releases"].map(|n| of(&format!("sync_tokens_{n}")));
            assert!(back <= given && given <= asked && asked <= back + 4, "{name}: {asked} {given} {back}");
            // 2 once both asked before either was given it.
            assert!((1..=2).contains(&of("sync_tokens_waiting_peak")), "{name}");
            let done = of("ckpt_done");
            // One that is late catches up, in some of its steps.
            let [steps, hasty] = ["s1.ckpt_walk_steps", "s1.ckpt_catchup_steps"].map(of);
            assert!(hasty <= steps && (hasty > 0 || !late), "{name}: {hasty} of {steps}");
            for (n, times) in [("sync_tokens_releases", 2), ("s0.ckpt_token_acquired", 1), ("ckpt_seq", 1)] {
                assert!((times * done..=times * (done + 2)).contains(&of(n)), "{name}: {n} {} of {done}", of(n));
            }
        }
    }
}

/// What the admin port says while answers wait for the log, and while one shard stands still and requests, lookups and
/// transfers for it wait.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn what_waits_is_shown_as_the_cxx_engine_shows_it() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("waits");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let flags = ["--debug-admin", "--group-commit-us", "300000"];
    let both = [&*cxx, Path::new(RUST)].map(|bin| {
        let dir = w.path().join(bin.file_name().unwrap());
        let mut e = Client::start_with(bin, &dir, &auth, 2, &flags);
        let ids = [0, 0, 1].map(|s| {
            e.entry = s;
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(100, 1, b"a@b", b"n")).id
        });
        std::thread::sleep(Duration::from_millis(20));
        let mut said: Vec<Vec<(String, String)>> = Vec::new();
        let some = |line: &str, names: &str, e: &Client| -> Vec<(String, String)> {
            e.facts(line)
                .into_iter()
                .filter(|f| names.split(' ').any(|n| n == f.0.rsplit('.').next().unwrap()))
                .collect()
        };
        let waiting = "waiters_now waiters_peak waiter_bytes_now waiter_bytes_peak pending_now pending_peak emits_now \
            emits_peak index_pending wal_undurable wal_active_bytes_now intake_exchanges_live \
            intake_staged_now intake_window_outstanding intake_window_waits";
        // Behind the log: answers of this shard, some of them for the other one's client, and what a transfer sends.
        let mut own = [exec(OP_DEPOSIT, ids[0], &amount_args(1, 1)), exec(OP_GET, ids[0], &[])].concat().repeat(3);
        own.extend(exec(OP_TRANSFER, ids[1], &transfer_args(ids[2], 5, 1)));
        own.extend(exec(OP_SET_EMAIL, ids[1], &set_email_args(1, b"new@b"))); // its key waits in the index
        e.conns[0].write_all(&own).unwrap();
        while e.fact("GAUGES", "s0.index_pending") + e.fact("GAUGES", "s1.index_pending") == 0 {} // the last of them
        e.conns[1].write_all(&exec(OP_DEPOSIT, ids[1], &amount_args(1, 1))).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        said.push(some("GAUGES", waiting, &e));
        said.push(some("RESOURCES", "waiters overflow emits_in_flight emits_held wal_unacked wal_undurable", &e));
        said.push(some("STATUS", "writes_waiting", &e));
        for (conn, answers) in [(0, 8), (1, 1)] {
            for _ in 0..answers {
                assert_eq!(status(&mut e.conns[conn]), 0);
            }
        }
        e.settle(&ids);
        // Shard 1 stands still.
        assert_eq!(e.admin("DEBUG STALL 1 2500"), "OK");
        std::thread::sleep(Duration::from_millis(50));
        let mut far = exec(OP_GET, ids[2], &[]).repeat(5);
        far.extend(exec(OP_TRANSFER, ids[0], &transfer_args(ids[2], 5, 1)));
        far.extend(lookup("a@b", 10).repeat(1200)); // more than the 1,024 a ring takes
        e.conns[0].write_all(&far).unwrap();
        std::thread::sleep(Duration::from_millis(800));
        said.push(some("GAUGES 0", waiting, &e));
        said.push(some("RESOURCES", "waiters overflow emits_in_flight emits_held wal_unacked wal_undurable", &e));
        for _ in 0..5 + 1 + 1200 {
            assert_eq!(status(&mut e.conns[0]), 0);
        }
        // More transfers for shard 1 than the 64 it may be sent while it takes none.
        e.settle(&ids);
        assert_eq!(e.admin("DEBUG STALL 1 1000"), "OK");
        std::thread::sleep(Duration::from_millis(50));
        let many: Vec<u8> =
            [0, 1].iter().flat_map(|&i| exec(OP_TRANSFER, ids[i], &transfer_args(ids[2], 1, 1)).repeat(40)).collect();
        e.conns[0].write_all(&many).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        said.push(some("GAUGES 0", "intake_window_outstanding intake_exchanges_live", &e));
        assert!(e.fact("GAUGES", "s0.intake_window_waits") > 0);
        for _ in 0..80 {
            assert_eq!(status(&mut e.conns[0]), 0);
        }
        // At a start every account is asked for what it left unfinished.
        e.settle(&ids);
        e.kill();
        let e = Client::start_with(bin, &dir, &auth, 2, &[]);
        while e.fact("GAUGES", "s0.intake_resume_active") + e.fact("GAUGES", "s1.intake_resume_active") != 0 {}
        std::thread::sleep(Duration::from_millis(20));
        said.push(some("GAUGES", "intake_resume_passes intake_resume_triggers intake_resume_objects", &e));
        said
    });
    for (c, r) in both[0].iter().zip(&both[1]) {
        assert!(c == r, "{:?}", c.iter().zip(r).filter(|(c, r)| c != r).collect::<Vec<_>>());
    }
    let not_zero: HashSet<_> = both[0].iter().flatten().filter(|f| f.1 != "0").map(|f| f.0.as_str()).collect();
    for name in [
        "waiters",
        "overflow",
        "emits_in_flight",
        "wal_undurable",
        "writes_waiting",
        "s0.pending_now",
        "s0.emits_peak",
        "s0.index_pending",
        "s0.intake_window_outstanding",
        "s1.intake_resume_objects",
    ] {
        assert!(not_zero.contains(name), "{name}");
    }
}

/// One burst over each budget: the same requests are refused, and the gauges count the same.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn refusals_are_counted_as_the_cxx_engine_counts_them() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("refused");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let new = [(&*cxx, "c"), (Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), "r")]
        .map(|(bin, name)| (Client::start(bin, &w.path().join(name), &auth, 2), ()));
    std::thread::sleep(Duration::from_millis(20)); // the first values are published
    same_gauges(&new, "GAUGES");
    for (budget, bytes, counter) in [
        ("--waiter-budget-bytes", "1000", "refused_waiter"),
        ("--wal-buffer-budget-bytes", "1000", "refused_wal_buffer"),
        ("--pending-budget", "3", "refused_pending"),
    ] {
        let both = [(&*cxx, "c"), (Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), "r")].map(|(bin, name)| {
            let dir = w.path().join(format!("{name}{budget}"));
            // The commit waits long enough for the whole burst to be behind it.
            let mut e = Client::start_with(bin, &dir, &auth, 2, &[budget, bytes, "--group-commit-us", "100000"]);
            let ids = [0, 1].map(|s| {
                e.entry = s;
                e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"a@b", b"n")).id
            });
            e.entry = 0;
            let answers = e.burst(&[ids[0], ids[0], ids[1], ids[1], ids[1], ids[1], ids[0], ids[1], ids[0], ids[0]]);
            (e, answers)
        });
        assert_eq!(both[0].1, both[1].1, "{budget}");
        assert!(both[0].1.iter().any(|a| a.1 == 9) && both[0].1.iter().any(|a| a.1 == 0), "{budget}: {:?}", both[0].1);
        std::thread::sleep(Duration::from_millis(20)); // the last values are published
        let facts = both[0].0.facts("GAUGES");
        assert!(facts.iter().any(|(k, v)| k.ends_with(counter) && v != "0"), "{counter}");
        same_gauges(&both, "GAUGES");
    }
    // The part of a lookup that goes to another shard counts for nothing up to 16 bytes: beside a deposit of 256 + 16
    // there is room for its 256 only.
    let both = [(&*cxx, "c"), (Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), "r")].map(|(bin, name)| {
        let flags = ["--waiter-budget-bytes", "530", "--group-commit-us", "300000"];
        let mut e = Client::start_with(bin, &w.path().join(format!("{name}part")), &auth, 2, &flags);
        e.entry = 1;
        let id = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"a@b", b"n")).id;
        e.conns[1].write_all(&exec(OP_DEPOSIT, id, &amount_args(1, 1))).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        e.conns[0].write_all(&lookup("a@b", 10)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let held = e.fact("GAUGES", "s1.waiter_bytes_now");
        e.conns[0].write_all(&lookup("a@b", 10)).unwrap();
        (held, status(&mut e.conns[0]), status(&mut e.conns[0]), status(&mut e.conns[1]))
    });
    assert_eq!(both, [(528, 9, 0, 0); 2]); // the one refused does not wait
}

fn exec(op: u32, target: ObjectId, args: &[u8]) -> Vec<u8> {
    let mut f = ((48 + args.len()) as u32).to_le_bytes().to_vec();
    f.extend_from_slice(&[EXEC, 0, 0, 0]);
    f.extend_from_slice(&op.to_le_bytes());
    f.resize(24, 0);
    f.extend_from_slice(&target.to_bytes());
    f.resize(48, 0);
    f.extend_from_slice(args);
    f
}

/// Answers that wait leave in log order: a read of an object goes with its last write, ahead of a later write.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn waiting_answers_leave_in_log_order_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("order");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for (bin, name) in [(&*cxx, "c"), (Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), "r")] {
        let mut e = Client::start_with(bin, &w.path().join(name), &auth, 2, &["--group-commit-us", "200000"]);
        for (home, entry) in [(0, 0), (1, 0)] {
            e.entry = home;
            let [a, b] =
                [0, 1].map(|_| e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"a@b", b"n")).id);
            let write = |id| exec(OP_DEPOSIT, id, &amount_args(1, 1));
            let mut all = [write(b), write(a), exec(OP_GET_BALANCE, b, &[]), write(b), exec(OP_GET_BALANCE, a, &[])];
            (1..).zip(&mut all).for_each(|(i, f)| f[16] = i);
            let conn = &mut e.conns[entry];
            conn.write_all(&all.concat()).unwrap();
            let mut got = vec![0; 5 * 64];
            conn.read_exact(&mut got).unwrap();
            let order: Vec<u8> = got.chunks(64).map(|f| f[16]).collect();
            assert_eq!(order, [1, 3, 2, 5, 4], "{name}, home {home}");
        }
    }
}

/// A client that reads late gets every answer, one with more than 8 MiB of answers waiting is closed, one that goes
/// away is forgotten, and a stalled shard's full queue refuses what it cannot hold.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn clients_that_misbehave_are_treated_as_by_the_cxx_engine() {
    const READS: usize = 50_000;
    const WRITES: usize = 90_000;
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("clients");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for (bin, name) in [(&*cxx, "c"), (Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), "r")] {
        let mut e =
            Client::start_with(bin, &w.path().join(name), &auth, 2, &["--group-commit-us", "1000000", "--debug-admin"]);
        let ids = [0, 1].map(|s| {
            e.entry = s;
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"a@b", b"n")).id
        });
        let answer = 48 + e.call(EXEC, 0, OP_GET, ids[1], 0, &[]).result.len();
        let reads = exec(OP_GET, ids[0], &[]).repeat(READS);
        // The bytes that come back for `first` and the reads, asked for after `wait` ms.
        let late = |first: &[u8], wait: u64| {
            let mut c = TcpStream::connect(e.conns[0].peer_addr().unwrap()).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let mut out = c.try_clone().unwrap();
            let all = [first, &reads].concat();
            let writer = std::thread::spawn(move || out.write_all(&all).is_ok());
            std::thread::sleep(Duration::from_millis(wait));
            let (mut got, mut buf) = (0, vec![0; 1 << 20]);
            while got < READS * answer {
                match c.read(&mut buf) {
                    Ok(n @ 1..) => got += n,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        panic!("{name}: neither answers nor closes")
                    }
                    _ => break,
                }
            }
            drop(c);
            writer.join().unwrap();
            got
        };
        assert_eq!(late(&[], 500), READS * answer, "{name}");
        // Behind a deposit the reads wait for its commit, which releases them all.
        let released = late(&exec(OP_DEPOSIT, ids[0], &amount_args(1, 1)), 1500);
        assert!(released < READS * answer, "{name}: {released}");
        for _ in 0..20 {
            let mut c = TcpStream::connect(e.conns[0].peer_addr().unwrap()).unwrap();
            c.write_all(&reads[..48 * 5000]).unwrap();
            c.read_exact(&mut [0]).unwrap();
        }
        e.entry = 0;
        assert_eq!(e.call(EXEC, 0, OP_GET, ids[0], 0, &[]).status, Status::Ok, "{name}");
        assert!(e.admin("DEBUG STALL 1 300").starts_with("OK"));
        let burst = e.burst(&vec![ids[1]; WRITES]);
        assert!(burst.iter().map(|a| a.0).eq(0..WRITES as u64), "{name}");
        let refused = burst.iter().filter(|a| a.1 == 9).count() as u64;
        assert!(refused > 0 && refused < WRITES as u64, "{name}: {refused}");
        assert_eq!(e.fact("GAUGES", "s0.refused_ring"), refused, "{name}");
    }
}

/// Every reply of the admin port: the same keys in the same order, the same refusals, and the same values where both
/// engines have what is counted.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn the_admin_port_answers_as_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let rust = Path::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    let w = TestDir::new("admin");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    // `stall_shard` says which of two shards that are not stuck was seen last; a stuck one is asked for below.
    let own = [
        "uuid",
        "leases",
        "rss_kb",
        "hwm_kb",
        "heap_live",
        "main_ms",
        "stall_shard",
        "adm_q_hw",
        "adm_half_hw",
        "adm_out_hw",
    ];
    for data in [true, false] {
        let both = [(&*cxx, "c"), (rust, "r")].map(|(bin, name)| {
            let (dir, out) = (w.path().join(format!("{name}{data}")), w.path().join(format!("{name}{data}-out")));
            std::fs::create_dir(&out).unwrap();
            let flags = ["--debug-admin", "--audit-dir", out.to_str().unwrap()];
            let mut e = Client::start_with(bin, if data { &dir } else { Path::new("") }, &auth, 2, &flags);
            let mut ids = Vec::new();
            for i in 0..40 {
                e.entry = i % 2;
                ids.push(e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(i as i64, 1, b"a@b", b"n")).id);
            }
            for (i, id) in ids.iter().enumerate() {
                e.entry = i / 2 % 2;
                assert_eq!(e.call(EXEC, 0, OP_DEPOSIT, *id, 0, &amount_args(100, 1)).status, Status::Ok);
            }
            assert_eq!(e.call(EXEC, 0, OP_WITHDRAW, ids[3], 0, &amount_args(103, 1)).status, Status::Ok);
            assert_eq!(e.call(DELETE, 0, 0, ids[3], 0, &[]).status, Status::Ok);
            std::thread::sleep(Duration::from_millis(20)); // the last values are published
            (e, out)
        });
        let same = |line: &str| {
            let [c, r] = both.each_ref().map(|(e, _)| e.admin(line));
            assert_eq!(c, r, "{line}");
            c
        };
        assert_eq!(same("AUDIT"), format!("AUDIT 39 {} 0 1 0 0", 39 * 100 + 780 - 3));
        for refused in [
            "NOPE",
            "health",
            "HEALTH ",
            "STATUS x",
            "RESOURCES ",
            "PROMOTE",
            "GAUGES 2",
            "GAUGES x",
            "GAUGES 1x",
            "GAUGES -1",
            "AUDIT ../x",
            "AUDIT .x",
            "AUDIT a/b",
            "AUDIT a b",
            "DEBUG STALL 2 1",
            "DEBUG STALL 0",
            "DEBUG STALL 0 600001",
            "DEBUG STALL",
            "DEBUG STALL ",
            "DEBUG X",
            "DEBUG ",
            "DEBUG",
        ] {
            assert!(same(refused).starts_with("NO "), "{refused}");
        }
        same("AUDIT all");
        let [c, r] = both.each_ref().map(|(_, out)| {
            let text = std::fs::read_to_string(out.join("all")).unwrap();
            let mut all: Vec<_> = text.lines().map(|l| l.split_once(' ').unwrap().1.to_string()).collect();
            assert!(text.lines().all(|l| l.split_once(' ').unwrap().0.parse::<ObjectId>().is_ok()));
            all.sort();
            all
        });
        assert_eq!(c, r);

        for line in ["HEALTH", "STATUS", "RESOURCES"] {
            // A connection leaves `adm_half` a moment after its line is read.
            let start = Instant::now();
            loop {
                let [c, r] = both.each_ref().map(|(e, _)| e.facts(line));
                assert!(c.iter().map(|f| &f.0).eq(r.iter().map(|f| &f.0)), "{line}");
                let other = c.iter().zip(&r).find(|(c, r)| c != r && !own.contains(&&*c.0) && c.0 != "ckpt_last_ms");
                match other {
                    None => break,
                    Some(f) => assert!(start.elapsed() < Duration::from_secs(1), "{line}: {f:?}"),
                }
            }
        }
        for line in ["GAUGES", "GAUGES 1", "GAUGES  0"] {
            same_gauges(&both, line);
        }

        // A stuck shard: what is published still answers, and says so. What asks the shards waits.
        for (e, _) in &both {
            let start = Instant::now();
            assert_eq!(e.admin("DEBUG STALL 1 1000"), "OK");
            std::thread::sleep(Duration::from_millis(300));
            let (ms, shard) = (e.fact("HEALTH", "stall_ms"), e.fact("HEALTH", "stall_shard"));
            assert!((200..600).contains(&ms) && shard == 1, "stall_ms {ms} stall_shard {shard}");
            e.admin("GAUGES");
            assert!(start.elapsed() < Duration::from_millis(700), "{:?}", start.elapsed());
            // One asks the shards, 16 wait for it, and more are turned away.
            let replies: Vec<String> = std::thread::scope(|t| {
                let mut all = vec![t.spawn(|| e.admin("STATUS"))];
                std::thread::sleep(Duration::from_millis(50));
                all.extend((1..20).map(|_| t.spawn(|| e.admin("STATUS"))));
                all.into_iter().map(|t| t.join().unwrap()).collect()
            });
            assert_eq!(replies.iter().filter(|r| *r == "NO busy").count(), 3);
            assert_eq!(e.fact("HEALTH", "adm_busy"), 3);
            assert!(start.elapsed() >= Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(50));
            assert!(e.fact("HEALTH", "stall_ms") < 30);
        }
    }
}

/// AUDIT replaces a list without a sync.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn an_audit_list_is_not_synced() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("audit-sync");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for bin in [&*cxx, Path::new(RUST)] {
        let bin = preloaded(w.path(), "no_sync.c", bin);
        let e = Client::start_with(&bin, Path::new(""), &auth, 1, &["--audit-dir", w.path().to_str().unwrap()]);
        for _ in 0..2 {
            assert_eq!(e.admin("AUDIT list"), "AUDIT 0 0 0 1 0 0");
        }
    }
}

/// The memory that objects take grows with them, by not much more than their size, and is given back.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn memory_in_use_follows_the_objects_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("heap");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for bin in [&*cxx, Path::new(RUST)] {
        let name = bin.display();
        let mut e = Client::start_with(bin, Path::new(""), &auth, 1, &[]);
        let none = e.fact("RESOURCES", "heap_live");
        let args = create_args(0, 1, b"a@b", b"n");
        let ids: Vec<_> = (0..4000).map(|_| e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &args).id).collect();
        let full = e.fact("RESOURCES", "heap_live") - none;
        assert!((4000 * 184..4000 * 512).contains(&full), "{name}: {full}");
        for some in ids[..3000].chunks(50) {
            assert!(e.pipeline(DELETE, 0, some, &[]).iter().all(|a| a.1 == 0), "{name}");
        }
        let begun = Instant::now();
        while e.fact("RESOURCES", "heap_live") - none > full / 2 {
            assert!(
                begun.elapsed() < Duration::from_secs(10),
                "{name}: {} of {full}",
                e.fact("RESOURCES", "heap_live")
            );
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
    for (first, second) in [(&rust, &cxx), (&cxx, &rust)] {
        let mut running = Client::start(first, d.path(), &auth, 1);
        // A running C++ server checkpoints on its own, so only the Rust one's directory stands still, once its thread
        // has made the next segment.
        let before = (first == &rust).then(|| {
            let len = |name: &str| std::fs::metadata(d.path().join("wal/s000").join(name)).map_or(0, |m| m.len());
            while len("spare.tmp") == 0 || len("spare.tmp") != len("0000000000000001.wal") {
                std::thread::sleep(Duration::from_millis(1));
            }
            snapshot(d.path())
        });
        let log = std::fs::File::create(w.path().join("log")).unwrap();
        let port = free_ports(1);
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
        assert!(
            ended.is_some_and(|e| !e.success()) && said.contains("is in use by another engine"),
            "{}: {ended:?} {said}",
            second.display()
        );
        assert!(before.is_none_or(|b| b == snapshot(d.path())), "a refused C++ start changed the directory");
        let r = running.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(5, 1, b"a@b", b"n"));
        assert_eq!(r.status, Status::Ok);
    }
}

/// The history file means the same to both: C++ keeps the ID that answers for a group Rust dropped, and takes a new
/// one if Rust did not start since.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_dropped_group_is_answered_for_once_by_either_engine() {
    let _one = ONE.lock();
    let (cxx, rust) = (cxx_bin(), PathBuf::from(env!("CARGO_BIN_EXE_snc_rs_server")));
    let (w, both, only_cxx) = (TestDir::new("fork-w"), TestDir::new("fork-both"), TestDir::new("fork-cxx"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for d in [&both, &only_cxx] {
        let history = |bin: &PathBuf| {
            drop(Client::start(bin, d.path(), &auth, 1));
            std::fs::read(d.path().join("history")).unwrap()
        };
        let first = history(&rust);
        let seg = wal::stream_dir(d.path(), 0).join("0000000000000001.wal");
        let head = std::fs::read(&seg).unwrap()[..wal::BLOCK].to_vec();
        std::fs::write(&seg, log(&head, &[&account_records(1..6, false, |lsn| lsn > 2)])).unwrap();
        let rusts = (d.path() == both.path()).then(|| history(&rust));
        let new = history(&cxx);
        assert_ne!(new[8..24], first[8..24]);
        assert_eq!(new[32..new.len() - 4], 5u64.to_le_bytes());
        assert!(rusts.is_none_or(|h| h == new));
    }
}

/// The engines take turns on one directory, killed each time after a checkpoint and more writes.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn either_engine_goes_on_from_the_others_checkpoint() {
    let _one = ONE.lock();
    let (cxx, rust) = (cxx_bin(), PathBuf::from(env!("CARGO_BIN_EXE_snc_rs_server")));
    let (w, d) = (TestDir::new("turns-w"), TestDir::new("turns"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let mut rng = Rng(seed());
    let (mut ids, mut want) = (Vec::new(), Vec::new());
    // The slot map's epoch counts how often the number of shards changed.
    drop(Client::start(&cxx, d.path(), &auth, 1));
    let map = |c: &mut Client| c.call(TOPOLOGY, 0, 0, ObjectId::NULL, 0, &[]).result;
    let (mut was, mut epoch) = (1, 1u32);
    let turns =
        [(&rust, 2), (&cxx, 2), (&rust, 4), (&rust, 4), (&cxx, 2), (&cxx, 2), (&rust, 2), (&cxx, 4), (&rust, 1)];
    for (bin, shards) in turns {
        let mut c = Client::start_with(bin, d.path(), &auth, shards, &["--checkpoint-s", "0.3"]);
        assert_eq!(all(&mut c, &ids), want, "{}", bin.display());
        epoch += u32::from(shards != was);
        was = shards;
        assert_eq!(map(&mut c)[..4], epoch.to_le_bytes(), "{}", bin.display());
        let mut work = |c: &mut Client, ids: &mut Vec<ObjectId>| {
            for _ in 0..200 {
                c.entry = rng.below(shards.into()) as usize;
                let id = ids.get(rng.below(ids.len().max(1) as u64) as usize).copied();
                match (rng.below(4), id) {
                    (0, Some(id)) => c.call(DELETE, 0, 0, id, 0, &[]),
                    (1, Some(id)) => c.call(EXEC, 0, OP_DEPOSIT, id, 0, &amount_args(1, 1)),
                    _ => {
                        let r = c.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"a@b", b"n"));
                        ids.push(r.id);
                        r
                    }
                };
            }
        };
        let taken = c.fact("RESOURCES", "ckpts");
        while c.fact("RESOURCES", "ckpts") < taken + 2 {
            work(&mut c, &mut ids);
        }
        work(&mut c, &mut ids);
        want = all(&mut c, &ids);
    }
    assert!(want.iter().any(|a| a.0 == Status::NotFound) && want.iter().any(|a| a.0 == Status::Ok));
}

/// What a server says that refuses this directory, and changes nothing in it.
fn refused_start(bin: &Path, dir: &Path, auth: &Authority, shards: u16) -> String {
    // C++ has written a new lease block by then, and a new history if the number of shards changes.
    let files = || {
        let mut all = snapshot(dir);
        let early =
            |p: &Path| matches!(p.file_name().unwrap().to_str(), Some("superblock.a" | "superblock.b" | "history"));
        all.retain(|p, _| bin != cxx_bin() || !early(p));
        all
    };
    let before = files();
    let mut e = Command::new(bin)
        .args([
            "--shards",
            &shards.to_string(),
            "--port",
            &free_ports(2).to_string(),
            "--leases",
            &format!("127.0.0.1:{}", auth.port),
        ])
        .args(["--lease-authority", &auth.id, "--data-dir"])
        .arg(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let begun = Instant::now();
    while e.try_wait().unwrap().is_none() && begun.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = e.kill(); // one that started
    let out = e.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(matches!(out.status.signal(), None | Some(6)) && !out.status.success(), "{}: {said}", bin.display());
    assert!(before == files(), "{} changed something: {said}", bin.display());
    said
}

/// One damage at a time to the files of a checkpoint that each engine took: both refuse the start, and say what is wrong
/// with the same words.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_damaged_checkpoint_is_refused_by_both() {
    const MANIFEST: &str = "superblock names a checkpoint with no valid manifest";
    const DIFFERS: &str = "checkpoint part differs from its manifest";
    let _one = ONE.lock();
    let (cxx, rust) = (cxx_bin(), PathBuf::from(env!("CARGO_BIN_EXE_snc_rs_server")));
    for (by, name) in [(&cxx, "cxx"), (&rust, "rust")] {
        let (w, d) = (TestDir::new("damage-w"), TestDir::new(&format!("damage-{name}")));
        std::fs::create_dir_all(w.path()).unwrap();
        let auth = Authority::start(&cxx, &w.path().join("state"));
        let mut c = Client::start_with(by, d.path(), &auth, 2, &["--checkpoint-s", "0.3"]);
        for i in 0..20 {
            c.entry = i % 2;
            c.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(i as i64, 1, b"a@b", b"n"));
        }
        let taken = c.fact("RESOURCES", "ckpts");
        while c.fact("RESOURCES", "ckpts") < taken + 2 {
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(c);

        let sb = recover(d.path()).unwrap().2;
        let (uuid, seq) = (sb.uuid, sb.active_ckpt);
        let m = Manifest::read(d.path(), seq, &uuid).unwrap();
        let at = d.path().join(format!("ckpt/{seq:016x}"));
        let (manifest, part) = (at.join("manifest"), at.join("part-001.ckpt"));
        let [wm, wp] = [&manifest, &part].map(|p| std::fs::read(p).unwrap());
        let changed = |b: &[u8], at: usize| {
            let mut b = b.to_vec();
            b[at] ^= 1;
            b
        };
        // The first record written anew, and all sums right.
        let first = |change: &dyn Fn(&mut Record)| {
            let (mut r, len) = wal::decode(&wp[BLOCK..]).unwrap();
            change(&mut r);
            let mut out = vec![0; wal::record_size(r.payload.len())];
            wal::encode(&r, &mut out);
            [&wp[..BLOCK], &out, &wp[BLOCK + len..]].concat()
        };
        let summed = |b: Vec<u8>| {
            let mut m = m.clone();
            (m.parts[1].bytes, m.parts[1].digest) = ((b.len() - BLOCK) as u64, hash(&b[BLOCK..]));
            (Some(m.encode(&uuid)), Some(b))
        };
        let own = |b: Vec<u8>| (Some(wm.clone()), Some(b));
        let whole = Some(wp.clone());
        let mut more = m.clone();
        more.parts[1].objects += 1;
        // The manifest names another start than the part: writes acknowledged in between would be missing.
        let started = |start: &dyn Fn(u64) -> u64| {
            let mut m = m.clone();
            m.start_lsn[1] = start(m.start_lsn[1]);
            (Some(m.encode(&uuid)), whole.clone())
        };
        // The type's number, its schema version, the length of its name, its name.
        let of = wm.windows(7).position(|w| w == b"Account").unwrap();
        let typed = |at: usize| {
            let mut b = wm[..wm.len() - 4].to_vec();
            b[at] ^= 32;
            b.extend(crc32c(&b).to_le_bytes());
            (Some(b), whole.clone())
        };
        let len = wal::decode(&wp[BLOCK..]).unwrap().1;
        let elsewhere = (1..).map(|n| ObjectId::new(n, 1)).find(|&id| owner(id, 2) == 0).unwrap();
        let damages = [
            ((None, whole.clone()), MANIFEST),
            ((Some(Vec::new()), whole.clone()), MANIFEST),
            ((Some(changed(&wm, 40)), whole.clone()), MANIFEST),
            ((Some(wm[..wm.len() - 1].to_vec()), whole.clone()), MANIFEST),
            (typed(of), "type catalog mismatch for type 256 (account): refusing to start"),
            (typed(of - 4), "type catalog mismatch for type 256 (Account): refusing to start"),
            (typed(of - 8), "type catalog mismatch for type 288 (Account): refusing to start"),
            ((Some(more.encode(&uuid)), whole.clone()), DIFFERS),
            (started(&|l| l + 1), DIFFERS),
            (started(&|l| l - 1), DIFFERS),
            ((Some(wm.clone()), None), "missing checkpoint part"),
            (own(wp[..BLOCK - 1].to_vec()), "short checkpoint part"),
            (own(changed(&wp, 0)), "bad checkpoint part header"),
            (own(std::fs::read(at.join("part-000.ckpt")).unwrap()), "bad checkpoint part header"),
            (own(changed(&wp, wp.len() - 20)), DIFFERS),
            (own(wp[..wp.len() - len].to_vec()), DIFFERS),
            (summed(changed(&wp, BLOCK + 60)), "corrupt checkpoint part"),
            (summed(first(&|r| r.rec_type = RecType::Update)), "non-image in part"),
            (summed(first(&|r| r.id = elsewhere)), "record in the wrong shard's stream"),
            (summed(first(&|r| r.payload = &r.payload[..8])), "type 256"),
            (summed(first(&|r| r.payload = [r.payload, &[0; 32]].concat().leak())), "type 256"), // an entry uncounted
        ];
        for (i, ((m, p), why)) in damages.into_iter().enumerate() {
            for (path, b) in [(&manifest, m), (&part, p)] {
                match b {
                    Some(b) => std::fs::write(path, b).unwrap(),
                    None => std::fs::remove_file(path).unwrap(),
                }
            }
            for (bin, shards) in [(&rust, 2), (&cxx, 2), (&rust, 1), (&cxx, 1)] {
                if bin == &cxx && shards == 1 && why.starts_with("record in the wrong") {
                    continue; // C++ asks for the owner only if the number of shards stays: it would move the object
                }
                let said = refused_start(bin, d.path(), &auth, shards);
                assert!(said.contains(why), "{name}'s, {i}, {why}, {}, {shards}: {said}", bin.display());
            }
        }
        std::fs::write(&manifest, &wm).unwrap();
        std::fs::write(&part, &wp).unwrap();
        for bin in [&rust, &cxx] {
            drop(Client::start(bin, d.path(), &auth, 2));
        }
    }
}

/// A segment that the checkpoint covers is not read: a damaged one, left where a crash may leave it, hurts nobody.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_covered_segment_is_not_read_by_either() {
    let _one = ONE.lock();
    let (cxx, rust) = (cxx_bin(), PathBuf::from(env!("CARGO_BIN_EXE_snc_rs_server")));
    let (w, d) = (TestDir::new("covered-w"), TestDir::new("covered"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let mut c = Client::start(&cxx, d.path(), &auth, 1);
    let args = create_args(7, 1, b"a@b", b"n");
    let ids = [(); 20].map(|()| c.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &args).id);
    c.kill();
    let first = d.path().join("wal/s000/0000000000000001.wal");
    let mut damaged = std::fs::read(&first).unwrap();
    damaged[BLOCK..3 * BLOCK].fill(0xa5);
    let c = Client::start_with(&cxx, d.path(), &auth, 1, &["--checkpoint-s", "0.2"]);
    let begun = Instant::now();
    while first.exists() {
        assert!(begun.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    c.kill();
    for bin in [&rust, &cxx] {
        std::fs::write(&first, &damaged).unwrap();
        let mut c = Client::start(bin, d.path(), &auth, 1);
        for id in ids {
            assert_eq!(c.call(EXEC, 0, OP_GET, id, 0, &[]).status, Status::Ok, "{}", bin.display());
        }
    }
}

/// What `spare.tmp` may not be: both refuse the start, and leave it.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_bad_spare_is_refused_by_both() {
    let _one = ONE.lock();
    let (cxx, rust) = (cxx_bin(), PathBuf::from(env!("CARGO_BIN_EXE_snc_rs_server")));
    let (w, d) = (TestDir::new("spare-w"), TestDir::new("spare"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let mut c = Client::start(&cxx, d.path(), &auth, 2);
    c.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(1, 1, b"a@b", b"n"));
    c.kill();
    let [own, other] = [0, 1].map(|s| {
        let mut all = std::fs::read_dir(d.path().join(format!("wal/s00{s}"))).unwrap().map(|e| e.unwrap().path());
        let mut b = std::fs::read(all.find(|p| p.extension().unwrap() == "wal").unwrap()).unwrap();
        b.truncate(2 * BLOCK);
        b
    });
    let spare = d.path().join("wal/s000/spare.tmp");
    let data = [vec![0; BLOCK], vec![1; BLOCK]].concat();
    for (bytes, why) in [
        (own, "WAL spare names an existing segment: "),
        (other, "WAL spare has a header for another stream, space or format: "),
        (data, "WAL spare holds data but no valid header: "),
    ] {
        std::fs::write(&spare, bytes).unwrap();
        for bin in [&rust, &cxx] {
            let said = refused_start(bin, d.path(), &auth, 2);
            assert!(said.contains(why), "{why}, {}: {said}", bin.display());
        }
    }
    std::fs::remove_file(&spare).unwrap();
    std::fs::create_dir(&spare).unwrap();
    for bin in [&rust, &cxx] {
        let said = refused_start(bin, d.path(), &auth, 2);
        assert!(said.contains("not a regular file: ") && said.contains("spare.tmp"), "{}: {said}", bin.display());
    }
    std::fs::remove_dir(&spare).unwrap();
    for bin in [&rust, &cxx] {
        Client::start(bin, d.path(), &auth, 2).kill();
    }
}

/// Every refused value of a checkpoint flag: the same words and the same exit status.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn checkpoint_flags_are_refused_with_the_same_words() {
    let cxx = cxx_bin();
    let refused = |bin: &Path, args: &[&str], tokens: &str| {
        let out = Command::new(bin).args(args).env("SNC_CKPT_SYNC_TOKENS", tokens).output().unwrap();
        (out.status.code(), String::from_utf8(out.stderr).unwrap())
    };
    let alike = |args: &[&str], tokens: &str| {
        let r = refused(Path::new(env!("CARGO_BIN_EXE_snc_rs_server")), args, tokens);
        assert!(matches!(r.0, Some(1 | 2)), "{args:?} {tokens}: {r:?}");
        assert_eq!(r, refused(&cxx, args, tokens), "{args:?} {tokens}");
    };
    let times = ["--ckpt-walk-min-us", "--ckpt-walk-max-us", "--ckpt-walk-ceiling-us", "--ckpt-walk-step-us"];
    let bad = [
        ("--checkpoint-s", &["-1", "x", ""][..]),
        ("--ckpt-pacing", &["", "yes", "ON"]),
        ("--ckpt-target-ms", &["", "x", "-1", "300001"]),
        ("--ckpt-max-age-ms", &["", "x", "-1", "29999"]),
        ("--ckpt-walk-batch", &["0", "x", "4294967296"]),
        ("--ckpt-io", &["", "sync"]),
        ("--ckpt-window", &["0", "65", "x"]),
        ("--ckpt-sync-tokens", &["257", "-1", "x"]),
    ];
    for (flag, values) in bad.into_iter().chain(times.map(|t| (t, &["0", "x", "60000001"][..]))) {
        values.iter().for_each(|v| alike(&[flag, v], "0"));
        alike(&[flag], "0");
    }
    alike(&["--ckpt-walk-min-us", "70", "--ckpt-walk-max-us", "65"], "0");
    alike(&["--ckpt-walk-max-us", "160", "--ckpt-walk-ceiling-us", "155"], "0");
    ["257", "x", "-1"].iter().for_each(|t| alike(&["--port", "1"], t));
}

/// A lookup is answered whole or refused: with a shard that stalls, and with too little room for what the others found or
/// for one more lookup. Nothing it kept stays counted.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn lookups_wait_and_are_refused_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("lookups");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let one = |bin: &Path, name: &str| {
        let flags = ["--waiter-budget-bytes", "1600", "--debug-admin"];
        let mut e = Client::start_with(bin, &w.path().join(name), &auth, 2, &flags);
        let mut ids = Vec::new();
        for (key, each) in [(&b"few"[..], 60), (b"many", 150), (b"one-sided", 0)] {
            for i in 0..2 * each {
                e.entry = i % 2;
                ids.push(e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, key, b"n")).id);
            }
        }
        e.entry = 1;
        for _ in 0..200 {
            ids.push(e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"one-sided", b"n")).id);
        }
        // The other shard waits for its own room first; what it sends needs none here if it is the last part.
        for (key, entry, status, n) in [
            ("few", 0, 0, 120),
            ("many", 0, 9, 0),
            ("few", 1, 0, 120),
            ("one-sided", 0, 0, 200),
            ("one-sided", 1, 9, 0),
        ] {
            e.entry = entry;
            let a = ask(&mut e.conns[entry], &lookup(key, 4096)).unwrap();
            assert_eq!((a[6], a.len()), (status, 48 + 16 * n), "{name}: {key} at shard {entry}");
        }
        e.entry = 0;
        assert_eq!(find(&mut e, &ids, b"many", 20).len(), 20);

        e.conns[1].set_nodelay(true).unwrap();
        assert_eq!(e.admin("DEBUG STALL 1 400"), "OK");
        let begun = Instant::now();
        let topology = [&[48, 0, 0, 0, TOPOLOGY][..], &[0; 43]].concat();
        e.conns[0].write_all(&[lookup("few", 4096), topology].concat()).unwrap();
        // The shard asked goes on meanwhile.
        for (n, late) in [(8 + 2 * 4096, false), (120 * 16, true)] {
            let mut a = vec![0; 48 + n];
            e.conns[0].read_exact(&mut a).unwrap();
            assert_eq!((u32_at(&a, 0) as usize, a[6]), (48 + n, 0), "{name}");
            assert_eq!(begun.elapsed() > Duration::from_millis(300), late, "{name}: {:?}", begun.elapsed());
        }

        // There is room for the start of so many only.
        assert_eq!(e.admin("DEBUG STALL 1 400"), "OK");
        let mut c = e.conns[0].try_clone().unwrap();
        let all = lookup("nobody", 1).repeat(3000);
        let send = std::thread::spawn(move || c.write_all(&all).unwrap());
        let mut counts = [0; 2];
        for _ in 0..3000 {
            let mut a = [0; 48];
            e.conns[0].read_exact(&mut a).unwrap();
            assert!(matches!(a[6], 0 | 9) && u32_at(&a, 0) == 48, "{name}: {a:?}");
            counts[usize::from(a[6] == 9)] += 1;
        }
        send.join().unwrap();
        std::thread::sleep(Duration::from_millis(20)); // the last values are published
        for still in ["waiters_now", "waiter_bytes_now", "pending_now", "index_pending"] {
            assert_eq!(e.fact("GAUGES", &format!("s0.{still}")), 0, "{name}: {still}");
        }
        (counts, e.fact("GAUGES", "s0.refused_waiter"))
    };
    let both = [(&*cxx, "c"), (Path::new(RUST), "r")].map(|(bin, name)| one(bin, name));
    assert_eq!(both, [([25, 2975], 2976); 2]);
}

/// Of three parts the first fits and the second does not: the answer must not hold the first.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_refused_lookup_names_nobody_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("lookup-part");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for (bin, name) in [(&*cxx, "c"), (Path::new(RUST), "r")] {
        let mut e = Client::start_with(bin, &w.path().join(name), &auth, 3, &["--waiter-budget-bytes", "1600"]);
        for (entry, n) in [(0, 40), (1, 80), (2, 80)] {
            e.entry = entry;
            for _ in 0..n {
                e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"k", b"n"));
            }
        }
        let a = ask(&mut e.conns[0], &lookup("k", 4096)).unwrap();
        assert_eq!((a[6], a.len()), (9, 48), "{name}");
    }
}

fn lookup(key: &str, max: u32) -> Vec<u8> {
    let args = [&max.to_le_bytes()[..], &[0; 4], key.as_bytes()].concat();
    let mut f = exec(EMAIL_INDEX, ObjectId::NULL, &args);
    f[4] = INDEX;
    f
}

/// Of the next answer.
fn status(c: &mut TcpStream) -> u8 {
    let mut a = [0; 48];
    c.read_exact(&mut a).unwrap();
    c.read_exact(&mut vec![0; u32::from_le_bytes(a[..4].try_into().unwrap()) as usize - 48]).unwrap();
    a[6]
}

/// A frame and its answer; None: the connection was closed instead.
fn ask(c: &mut TcpStream, frame: &[u8]) -> Option<Vec<u8>> {
    c.write_all(frame).ok()?;
    let mut a = vec![0; 48];
    c.read_exact(&mut a).ok()?;
    a.resize(u32_at(&a, 0) as usize, 0);
    c.read_exact(&mut a[48..]).ok()?;
    Some(a)
}

/// Random transfers among accounts of all shards, some full, some gone, some never there, each settled before the next
/// request: the same answers and at last the same accounts. Then each engine finishes what the other had open when it
/// was killed.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn transfers_answer_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let mut rng = Rng(seed());
    for (shards, memory) in [(1, false), (2, false), (3, true)] {
        let w = TestDir::new("transfer-w");
        std::fs::create_dir_all(w.path()).unwrap();
        let auth = Authority::start(&cxx, &w.path().join("state"));
        let dirs = ["c", "r"].map(|n| if memory { PathBuf::new() } else { w.path().join(n) });
        let mut both = [(&*cxx, &dirs[0]), (Path::new(RUST), &dirs[1])]
            .map(|(bin, dir)| (Client::start(bin, dir, &auth, shards), vec![ObjectId::new(7, 7)]));
        let mut seen = HashMap::new();
        for step in 0..3000 {
            let entry = rng.below(shards.into()) as usize;
            let n = both[0].1.len();
            let (a, b) = (rng.below(n as u64) as usize, rng.below(n as u64) as usize);
            let what = if n < 12 { 0 } else { rng.below(100) };
            let amount = [1, 7, 300, i64::MAX / 2][rng.below(4) as usize];
            let start = [0, 1000, i64::MAX - 3][rng.below(3) as usize];
            let opts = rng.below(4) as u8; // ALLOW_UNDURABLE, APPLIED
            let answers = both.each_mut().map(|(e, ids)| {
                e.entry = entry;
                let r = match what {
                    0..8 => {
                        let r = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(start, 1, b"", b""));
                        ids.push(r.id);
                        r
                    }
                    8..14 => e.call(DELETE, opts, 0, ids[a], 0, &[]),
                    14..24 => e.call(EXEC, opts, OP_DEPOSIT, ids[a], 0, &amount_args(amount, 7)),
                    24..30 => e.call(EXEC, opts, OP_WITHDRAW, ids[a], 0, &amount_args(start.max(1), 7)),
                    _ => e.call(EXEC, opts, OP_TRANSFER, ids[a], 0, &transfer_args(ids[b], amount, 7)),
                };
                e.settle(&[ids[a], ids[b]]);
                (r.status, r.app_code, r.version, r.result, (memory || opts == 0).then_some(r.durable))
            });
            assert_eq!(answers[0], answers[1], "step {step}: {what} from {a} to {b}, {amount} at {entry}");
            if what >= 30 {
                *seen.entry((answers[0].0, answers[0].1)).or_insert(0) += 1;
            }
        }
        eprintln!("{shards} shards: {seen:?}");
        assert!(
            [(Status::Ok, 0), (Status::App, APP_INSUFFICIENT_FUNDS), (Status::NotFound, 0), (Status::BadArgs, 0)]
                .iter()
                .all(|s| seen[s] > 5)
        );
        let accounts = both.each_mut().map(|(e, ids)| all(e, ids));
        assert_eq!(accounts[0], accounts[1]);
    }
}

/// Shard 2 stalls, so the transfers to it pile up. With C++'s budget the 1,025th is refused, and one that sends nothing
/// is not. Without it the shard is crowded at some point: then it takes reads only, of a client at another shard too.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn follow_ups_are_bounded_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("intake");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let gauge = |e: &Client, name: &str| e.fact("GAUGES", &format!("s0.{name}"));
    // The last message of an exchange waits for the log, and so does its answer.
    let quiet = |e: &Client| {
        let begun = Instant::now();
        while gauge(e, "intake_exchanges_started") == 0
            || ["intake_exchanges_live", "emits_now", "intake_window_outstanding"].iter().any(|n| gauge(e, n) > 0)
        {
            assert!(begun.elapsed() < Duration::from_secs(20), "an exchange did not end");
        }
    };
    let one = |bin: &Path, name: &str, env: &str| {
        let mut e = Client::start_with(bin, &w.path().join(name), &auth, 3, &["--debug-admin", env]);
        let mut make = |shard, n: usize| -> Vec<ObjectId> {
            e.entry = shard;
            let args = create_args(1000, 1, b"", b"");
            (0..n).map(|_| e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &args).id).collect()
        };
        let (from, to, near) = (make(0, 30), make(2, 1)[0], make(1, 1)[0]);
        std::thread::sleep(Duration::from_millis(20)); // published
        let mut at_first = e.facts("GAUGES");
        at_first.retain(|(k, _)| k.contains("intake_") || k.contains("emits_") || k.contains("followup"));
        e.entry = 0;
        let session = e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id;
        let mut first = in_session(session, 1, OP_TRANSFER, from[0], &transfer_args(to, 5, 1));
        assert_eq!(ask(&mut e.conns[0], &first).unwrap()[6], 0);
        quiet(&e);
        assert_eq!(e.admin("DEBUG STALL 2 3000"), "OK");
        let begun = Instant::now();
        std::thread::sleep(Duration::from_millis(50));

        let mut say = Vec::new();
        let mut ok = 0;
        for each in [40, 10] {
            let many: Vec<_> = from.iter().flat_map(|id| vec![*id; each]).collect();
            let done = e.pipeline(EXEC, OP_TRANSFER, &many, &transfer_args(to, 1, 1));
            let n = done.iter().filter(|a| a.1 == 0).count();
            assert!(done.iter().enumerate().all(|(i, a)| a.1 == if i < n { 0 } else { 9 }), "{name}: {done:?}");
            ok += n;
            std::thread::sleep(Duration::from_millis(20)); // the first of them leave
        }
        say.extend(["intake_exchanges_live", "emits_now", "intake_window_outstanding", "intake_staged_now"].map(|n| {
            // What the shard took in before it was crowded depends on its turns.
            let v = gauge(&e, n) as usize;
            if n == "intake_window_outstanding" || n == "intake_staged_now" { v } else { ok - v }
        }));
        let other = |kind, mut f: Vec<u8>| {
            f[4] = kind;
            f
        };
        let mut ask_all = |entry: usize| {
            for f in [
                exec(OP_GET_BALANCE, from[1], &[]),
                exec(OP_GET_BALANCE, near, &[]),
                exec(OP_DEPOSIT, from[1], &amount_args(1, 1)),
                exec(OP_TRANSFER, from[1], &transfer_args(from[2], 1, 1)),
                exec(OP_TRANSFER, from[1], &transfer_args(near, 1, 1)),
                exec(4242, from[1], &[]),
                other(CREATE, exec(TYPE_ID, ObjectId::NULL, &create_args(1, 1, b"", b""))),
                other(CREATE, exec(TYPE_ID, from[1], &create_args(1, 1, b"", b""))),
                other(DELETE, exec(0, from[3], &[])),
            ] {
                let a = ask(&mut e.conns[entry], &f).unwrap();
                say.push(a[6].into());
            }
        };
        ask_all(0);
        ask_all(1);
        // The repeat is answered in any case.
        let again = ask(&mut e.conns[0], &first).unwrap();
        say.extend([again[6], again[5] & RESP_REPLAYED].map(usize::from));
        first[48 + 16] = 2; // another number: a new one
        say.push(ask(&mut e.conns[0], &first).unwrap()[6].into());
        assert!(begun.elapsed() < Duration::from_millis(2900), "the stall was over too soon");
        std::thread::sleep(Duration::from_millis(20));
        say.extend(["refused_followup", "intake_refused_exchange", "intake_refused_owner"].map(|n| {
            let v = gauge(&e, n) as usize;
            if v > 100 { v + ok } else { v }
        }));

        e.settle(&from);
        quiet(&e);
        let last = gauge(&e, "intake_exchanges_started") as usize;
        say.push(last - ok);
        (at_first, ok, say)
    };
    for env in ["SNC_X=", "SNC_EXCHANGE_BUDGET=1000000", "SNC_FOLLOWUP_INTAKE=off"] {
        let both = [(&*cxx, "c"), (Path::new(RUST), "r")].map(|(bin, name)| one(bin, &format!("{name}-{env}"), env));
        eprintln!("{env} {:?}", both.each_ref().map(|b| (b.1, &b.2)));
        assert_eq!(both[0].2, both[1].2, "{env}");
        assert_eq!(both[0].0.len(), 102);
        for (c, r) in both[0].0.iter().zip(&both[1].0) {
            assert!(c == r || c.0.ends_with("resume_active"), "{env} {c:?} {r:?}");
        }
    }
}

/// Clients send numbered transfers while the server is killed over and over, and at times replaced with the other
/// engine. Each sends again what it has no answer to. Every transfer reaches its recipient once, or its source has the
/// amount back if there is none.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn transfers_are_paid_once_across_kills_and_engines() {
    const START: i64 = 1 << 40;
    let rounds = std::env::var("SNC_KILLS").map_or(12, |n| n.parse().unwrap());
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let mut rng = Rng(seed());
    for shards in [2u16, 4] {
        let w = TestDir::new("paid-w");
        std::fs::create_dir_all(w.path()).unwrap();
        let auth = Authority::start(&cxx, &w.path().join("state"));
        let dir = w.path().join("data");
        // Of each client: its shard, session and sources, and the next number without an answer.
        let mut clients: Vec<(usize, ObjectId, Vec<ObjectId>, u64)> = Vec::new();
        let mut to: Vec<ObjectId> = Vec::new();
        let new = |e: &mut Client, balance| {
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(balance, 1, b"", b"")).id
        };
        let what = |n: u64| ((n % 3) as usize, (n % 7) as usize, 1 + (n % 5) as i64);
        let mut open = 0;
        for round in 0..rounds {
            let bin = if round % 3 == 1 { &*cxx } else { Path::new(RUST) };
            open +=
                recover(&dir).map_or(0, |(o, ..)| o.values().filter(|o| o.payload.len() > PAYLOAD_LEN).count() as u64);
            let mut e = Client::start_with(bin, &dir, &auth, shards, &["--checkpoint-s", "0.05"]);
            if to.is_empty() {
                for i in 0..7 {
                    e.entry = i % usize::from(shards);
                    to.push(new(&mut e, 0));
                }
                // Two of them are gone.
                for id in &to[..2] {
                    assert_eq!(e.call(DELETE, 0, 0, *id, 0, &[]).status, Status::Ok);
                }
                for i in 0..24 {
                    e.entry = i % usize::from(shards);
                    let from = (0..3).map(|_| new(&mut e, START)).collect();
                    clients.push((e.entry, e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id, from, 1));
                }
            }
            let ports: Vec<_> = e.conns.iter().map(|c| c.peer_addr().unwrap()).collect();
            let life = Duration::from_millis(5 + rng.below(60));
            std::thread::scope(|s| {
                let all: Vec<_> = clients
                    .iter_mut()
                    .map(|(shard, session, from, next)| {
                        let (port, to) = (ports[*shard], &to);
                        s.spawn(move || {
                            let mut c = TcpStream::connect(port).unwrap();
                            let mut a = [0; 48 + 16];
                            loop {
                                let (from, (_, b, amount)) = (from[what(*next).0], what(*next));
                                let args = transfer_args(to[b], amount, 1);
                                let _ = c.write_all(&in_session(*session, *next, OP_TRANSFER, from, &args));
                                if c.read_exact(&mut a[..48]).is_err() {
                                    return;
                                }
                                let len = u32_at(&a, 0) as usize;
                                if c.read_exact(&mut a[48..len]).is_err() {
                                    return;
                                }
                                // C++ refuses more than so many follow-ups at once.
                                assert!(matches!(a[6], 0 | 9), "{next}: {a:?}");
                                *next += u64::from(a[6] == 0);
                            }
                        })
                    })
                    .collect();
                std::thread::sleep(life);
                e.child.kill().unwrap();
                all.into_iter().for_each(|t| t.join().unwrap());
            });
        }
        let mut e = Client::start(Path::new(RUST), &dir, &auth, shards);
        // Too many of them under way, and it begins no other.
        for (shard, _, from, _) in &clients {
            e.entry = *shard;
            e.settle(from);
        }
        let mut want = vec![0; 7];
        let mut done = 0;
        for (shard, session, from, next) in &clients {
            e.entry = *shard;
            let mut balances = vec![START; 3];
            for n in 1..=*next {
                let (a, b, amount) = what(n);
                if n == *next {
                    let args = transfer_args(to[b], amount, 1);
                    let r = e.call(EXEC, SEQUENCED, OP_TRANSFER, from[a], 0, &numbered(*session, n, &args));
                    assert_eq!(r.status, Status::Ok, "number {n}");
                }
                if b > 1 {
                    balances[a] -= amount;
                    want[b] += amount;
                }
            }
            e.settle(from);
            let now: Vec<_> = from.iter().map(|&id| balance(&e.call(EXEC, 0, OP_GET, id, 0, &[]).result).0).collect();
            assert_eq!(now, balances, "sources of a client that sent {next}");
            done += next;
        }
        e.settle(&to);
        for (id, want) in to.iter().zip(want).skip(2) {
            assert_eq!(balance(&e.call(EXEC, 0, OP_GET, *id, 0, &[]).result).0, want);
        }
        eprintln!("{shards} shards: {done} transfers, {open} accounts with some open at a start");
        assert!(done > 50 * rounds && open > rounds, "{done} {open}");
    }
}

/// An account may have 64 transfers open. What comes first when it has: no funds, then busy; to its own shard it still
/// pays.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn an_account_has_as_many_open_transfers_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("busy-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for bin in [&*cxx, Path::new(RUST)] {
        let name = bin.display();
        let mut e = Client::start_with(bin, Path::new(""), &auth, 2, &["--debug-admin"]);
        let mut create = |shard, balance| {
            e.entry = shard;
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(balance, 1, b"", b"")).id
        };
        let [from, near, far] = [(0, 100), (0, 0), (1, 0)].map(|(shard, balance)| create(shard, balance));
        e.entry = 0;
        assert_eq!(e.admin("DEBUG STALL 1 1000"), "OK");
        let mut pay = |to, amount| {
            let r = e.call(EXEC, 0, OP_TRANSFER, from, 0, &transfer_args(to, amount, 1));
            (r.status, r.app_code)
        };
        for n in 0..64 {
            assert_eq!(pay(far, 1), (Status::Ok, 0), "{name}: {n}");
        }
        assert_eq!(pay(far, 1), (Status::App, 4), "{name}");
        assert_eq!(pay(far, 37), (Status::App, 1), "{name}");
        assert_eq!(pay(near, 36), (Status::Ok, 0), "{name}");
        e.settle(&[from, far]);
        for (id, cents) in [(from, 0), (near, 36), (far, 64)] {
            assert_eq!(balance(&e.call(EXEC, 0, OP_GET, id, 0, &[]).result).0, cents, "{name}");
        }
    }
}

/// An account that has received 1,024 transfers whose sources did not answer yet is as large as its type may be.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn an_account_grows_as_large_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("large-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for bin in [&*cxx, Path::new(RUST)] {
        let name = bin.display();
        let mut e = Client::start_with(bin, Path::new(""), &auth, 2, &["--debug-admin", "SNC_FOLLOWUP_INTAKE=off"]);
        let mut create = |shard, balance| {
            e.entry = shard;
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(balance, 1, b"", b"")).id
        };
        let to = create(1, 0);
        let from: Vec<_> = (0..17).map(|_| create(0, 64)).collect();
        e.entry = 0;
        assert_eq!(e.admin("DEBUG STALL 1 1000"), "OK");
        let all: Vec<_> = from[..16].iter().flat_map(|&id| [id; 64]).collect();
        let sent = e.pipeline(EXEC, OP_TRANSFER, &all, &transfer_args(to, 1, 1));
        assert!(sent.iter().all(|a| a.1 == 0), "{name}");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(e.admin("DEBUG STALL 0 3000"), "OK");
        e.entry = 1;
        let begun = Instant::now();
        while balance(&e.call(EXEC, 0, OP_GET, to, 0, &[]).result).0 < 1024 {
            assert!(begun.elapsed() < Duration::from_secs(2), "{name}: the transfers did not arrive");
        }
        let r = e.call(EXEC, 0, OP_TRANSFER, to, 0, &transfer_args(from[16], 1, 1));
        assert_eq!((r.status, r.app_code), (Status::TooLarge, 0), "{name}");
        e.settle(&[to]);
        let r = e.call(EXEC, 0, OP_TRANSFER, to, 0, &transfer_args(from[16], 1, 1));
        assert_eq!((r.status, r.app_code), (Status::Ok, 0), "{name}");
    }
}

/// AUDIT counts a transfer as open until it is settled.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn an_audit_counts_open_transfers_as_the_cxx_engine_does() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("audit-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for bin in [&*cxx, Path::new(RUST)] {
        let mut e = Client::start_with(bin, Path::new(""), &auth, 2, &["--debug-admin"]);
        let ids = [0, 1].map(|s| {
            e.entry = s;
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(100, 1, b"", b"")).id
        });
        e.entry = 0;
        assert_eq!(e.admin("AUDIT"), "AUDIT 2 200 0 1 0 0");
        assert_eq!(e.admin("DEBUG STALL 1 300"), "OK");
        for _ in 0..3 {
            let r = e.call(EXEC, 0, OP_TRANSFER, ids[0], 0, &transfer_args(ids[1], 5, 1));
            assert_eq!(r.status, Status::Ok);
        }
        // The other shard may have received them by the time it is asked.
        let now = e.admin("AUDIT");
        assert!(["AUDIT 2 185 3 1 0 0", "AUDIT 2 200 6 1 0 0"].contains(&&*now), "{now} {}", bin.display());
        e.settle(&ids);
        assert_eq!(e.admin("AUDIT"), "AUDIT 2 200 0 1 0 0");
    }
}

/// The backup and restore of docs/BACKUP_RESTORE.md for one node, by each engine and put back under each: the state of
/// the copy, a repeat still known, and no ID a second time.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_backup_is_restored_by_either_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("backup-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let copy = |from: &Path, to: &Path| {
        let ok = Command::new("cp").args(["-a", "--reflink=never"]).args([from, to]).status().unwrap();
        assert!(ok.success());
    };
    let rust = Path::new(RUST);
    for (n, (saves, restores)) in [(&*cxx, rust), (rust, &*cxx), (rust, rust)].into_iter().enumerate() {
        let (dir, stage) = (w.path().join(format!("d{n}")), w.path().join(format!("s{n}")));
        let start = |bin| Client::start_with(bin, &dir, &auth, 2, &["--checkpoint-s", "0.05"]);
        let make = |e: &mut Client, balance| {
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(balance, 1, b"", b"")).id
        };
        let mut e = start(saves);
        let ids: Vec<_> = (0..40)
            .map(|i| {
                e.entry = i % 2;
                make(&mut e, 1000 + i as i64)
            })
            .collect();
        let (paying, still) = ids.split_at(20);
        let empty = make(&mut e, 0);
        e.entry = usize::from(owner(still[0], 2));
        let session = e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id;
        let deposit = numbered(session, 1, &amount_args(7, 1));
        assert_eq!(e.call(EXEC, SEQUENCED, OP_DEPOSIT, still[0], 0, &deposit).status, Status::Ok);
        std::thread::sleep(Duration::from_millis(150)); // some checkpoints
        e.entry = usize::from(owner(paying[0], 2));
        let sent = e.pipeline(EXEC, OP_TRANSFER, &[paying[0]; 30], &transfer_args(paying[1], 3, 1));
        assert!(sent.iter().all(|a| a.1 == 0));
        assert!(Command::new("kill").args(["-TERM", &e.child.id().to_string()]).status().unwrap().success());
        assert!(e.child.wait().unwrap().success(), "{} did not stop cleanly", saves.display());

        copy(&dir, &stage);
        let high = Command::new(cxx.with_file_name("snc_ctl")).arg("high-water").arg(&stage).output().unwrap();
        assert!(high.status.success() && String::from_utf8_lossy(&high.stdout).contains(&auth.id), "{high:?}");
        let history = std::fs::read(stage.join("history")).unwrap();
        std::fs::remove_file(stage.join("history")).unwrap();

        let mut e = start(saves);
        e.entry = usize::from(owner(still[1], 2));
        assert_eq!(e.call(EXEC, 0, OP_DEPOSIT, still[1], 0, &amount_args(500, 1)).status, Status::Ok);
        assert_eq!(e.call(DELETE, 0, 0, empty, 0, &[]).status, Status::Ok);
        let later: Vec<_> = (0..50).map(|_| make(&mut e, 5)).collect();
        e.kill();

        std::fs::remove_dir_all(&dir).unwrap();
        copy(&stage, &dir);
        for bin in [restores, saves] {
            let mut e = start(bin);
            e.settle(&ids);
            let now: Vec<_> = ids.iter().map(|&id| balance(&e.call(EXEC, 0, OP_GET, id, 0, &[]).result).0).collect();
            let mut want: Vec<_> = (0..40).map(|i| 1000 + i).collect();
            want[20] += 7;
            (want[0], want[1]) = (want[0] - 90, want[1] + 90);
            assert_eq!(now, want, "{} after {}", bin.display(), saves.display());
            assert_eq!(e.call(EXEC, 0, OP_GET, empty, 0, &[]).status, Status::Ok);
            assert!(later.iter().all(|&id| e.call(EXEC, 0, OP_GET, id, 0, &[]).status == Status::NotFound));
            e.entry = usize::from(owner(still[0], 2));
            let again = e.call(EXEC, SEQUENCED, OP_DEPOSIT, still[0], 0, &deposit);
            assert!(again.status == Status::Ok && again.replayed, "{again:?}");
            let newest = later.iter().map(ObjectId::lease).max().unwrap();
            assert!((0..50).all(|_| make(&mut e, 0).lease() > newest));
        }
        assert_ne!(std::fs::read(dir.join("history")).unwrap()[8..24], history[8..24]);
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn in_session(session: ObjectId, n: u64, op: u32, id: ObjectId, args: &[u8]) -> Vec<u8> {
    let mut f = exec(op, id, &numbered(session, n, args));
    f[5] = SEQUENCED;
    f
}

const RUST: &str = env!("CARGO_BIN_EXE_snc_rs_server");

/// AFR-R-62: what a client sent on an earlier connection must not run once it has gone on on a later one.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_late_copy_closes_its_connection_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("late-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for bin in [&*cxx, Path::new(RUST)] {
        let mut e = Client::start(bin, Path::new(""), &auth, 2);
        let id = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"", b"")).id;
        let [session, other] = [(); 2].map(|_| e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id);
        let to = e.conns[0].peer_addr().unwrap();
        let get = exec(OP_GET_BALANCE, id, &[]);
        let dial = || {
            let mut c = TcpStream::connect(to).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            assert!(ask(&mut c, &get).is_some());
            c
        };
        let deposit = |session, n| in_session(session, n, OP_DEPOSIT, id, &amount_args(1, 1));
        let status = |a: Option<Vec<u8>>| a.map(|a| (a[5] & RESP_REPLAYED != 0, a[6]));
        let mut c: [TcpStream; 5] = std::array::from_fn(|_| dial());
        assert_eq!(status(ask(&mut c[1], &deposit(session, 1))), Some((false, 0)));
        assert_eq!(status(ask(&mut c[1], &deposit(other, 1))), Some((false, 0)));
        assert_eq!(status(ask(&mut c[3], &deposit(session, 1))), Some((true, 0)));
        // A read, a request that ran and one with no number all take the session over, or are late, the same.
        let read = in_session(session, 0, OP_GET_BALANCE, id, &[]);
        assert_eq!(status(ask(&mut c[0], &read)), None, "{}", bin.display());
        assert_eq!(status(ask(&mut c[1], &deposit(other, 2))), Some((false, 0)));
        assert_eq!(status(ask(&mut c[1], &get)), Some((false, 0)));
        // What came before it is answered or not, but nothing after it runs.
        let _ = c[1].write_all(&[deposit(other, 3), deposit(session, 2), deposit(other, 4)].concat());
        let _ = c[1].read_to_end(&mut Vec::new());
        assert_eq!(status(ask(&mut c[4], &read)), Some((false, 0)));
        assert_eq!(status(ask(&mut c[3], &deposit(session, 2))), None);
        assert_eq!(status(ask(&mut c[2], &deposit(ObjectId::new(7, 7), 1))), Some((false, 20)));
        let new = &mut c[4];
        assert_eq!(status(ask(new, &deposit(other, 4))), Some((false, 0)), "number 4 ran on the old connection");
        assert_eq!(status(ask(new, &deposit(other, 3))), Some((true, 13)));
        assert_eq!(status(ask(new, &deposit(session, 2))), Some((false, 0)), "number 2 ran on the old connection");
        let r = e.call(EXEC, 0, OP_GET_BALANCE, id, 0, &[]);
        assert_eq!(r.version, 7, "{}", bin.display());
    }
}

/// Which connection counts as a session's newest: also one that has closed, or whose first request was refused; after
/// a restart the first to use the session; and none for a session that is not there.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn the_newest_connection_is_the_same_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("newest-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for (bin, name) in [(&*cxx, "c"), (Path::new(RUST), "r")] {
        let dir = w.path().join(name);
        let mut e = Client::start(bin, &dir, &auth, 1);
        let id = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"", b"")).id;
        let [closed, refused, restarted] = [(); 3].map(|_| e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id);
        let deposit = |session, n| in_session(session, n, OP_DEPOSIT, id, &amount_args(1, 1));
        let read = |session| in_session(session, 0, OP_GET_BALANCE, id, &[]);
        let status = |a: Option<Vec<u8>>| a.map(|a| a[6]);
        let dial = |e: &Client| {
            let mut c = TcpStream::connect(e.conns[0].peer_addr().unwrap()).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            assert_eq!(status(ask(&mut c, &exec(OP_GET_BALANCE, id, &[]))), Some(0));
            c
        };
        let mut old: [TcpStream; 4] = std::array::from_fn(|_| dial(&e));
        for (c, session) in old.iter_mut().zip([closed, refused, restarted]) {
            assert_eq!(status(ask(c, &deposit(session, 1))), Some(0), "{name}");
        }
        assert_eq!(status(ask(&mut dial(&e), &deposit(closed, 2))), Some(0));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(status(ask(&mut old[0], &deposit(closed, 3))), None, "{name}: the newer one has closed");
        let mut new = dial(&e);
        assert_eq!(status(ask(&mut new, &in_session(refused, 2, 99, id, &[]))), Some(3));
        assert_eq!(status(ask(&mut old[1], &deposit(refused, 3))), None, "{name}: the newer one was refused");
        let nobody = ObjectId::new(7, 7);
        for c in [&mut new, &mut old[3]] {
            assert_eq!(status(ask(c, &read(nobody))), Some(0), "{name}");
        }
        assert_eq!(status(ask(&mut new, &deposit(restarted, 2))), Some(0));
        assert_eq!(e.call(EXEC, 0, OP_GET_BALANCE, id, 0, &[]).version, 6, "{name}");

        drop(e);
        e = Client::start(bin, &dir, &auth, 1);
        let [mut older, mut newer] = [(); 2].map(|_| dial(&e));
        assert_eq!(status(ask(&mut older, &deposit(restarted, 3))), Some(0), "{name}");
        assert_eq!(status(ask(&mut newer, &read(restarted))), Some(0));
        assert_eq!(status(ask(&mut older, &deposit(restarted, 4))), None, "{name}");
        // The balance's version counts what ran.
        assert_eq!(e.call(EXEC, 0, OP_GET_BALANCE, id, 0, &[]).version, 7, "{name}");
    }
}

/// Two gauges with something in them: repeats refused for lack of waiting room, and lookups refused because the other
/// shard's ring is full. `CLUSTER` is answered whatever its flags.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn refused_repeats_and_lookups_are_counted_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("counted");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let answers = |c: &mut TcpStream, n| {
        let mut all = Vec::new();
        for _ in 0..n {
            let mut h = [0; 48];
            c.read_exact(&mut h).unwrap();
            c.read_exact(&mut vec![0; u32_at(&h, 0) as usize - 48]).unwrap();
            all.push((h[5] & RESP_REPLAYED != 0, h[6]));
        }
        all
    };
    let settled = |e: &Client, key: &str| {
        std::thread::sleep(Duration::from_millis(20)); // the last values are published
        e.fact("GAUGES", key)
    };
    let one = |bin: &Path, name: &str| {
        let mut e = Client::start_with(bin, &w.path().join(name), &auth, 1, &["--waiter-budget-bytes", "1600"]);
        let id = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"", b"")).id;
        let session = e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id;
        let c = &mut e.conns[0];
        c.write_all(&in_session(session, 1, OP_DEPOSIT, id, &amount_args(1, 1)).repeat(1000)).unwrap();
        let all = answers(c, 1000);
        assert_eq!(all.iter().filter(|a| !a.0).collect::<Vec<_>>(), [&(false, 0)], "{name}");
        let refused = all.iter().filter(|a| **a == (true, 9)).count();
        assert!(refused > 0 && settled(&e, "s0.refused_replay") == refused as u64, "{name}: {refused}");
        assert_eq!(e.call(EXEC, 0, OP_GET_BALANCE, id, 0, &[]).version, 2);
        drop(e);

        let mut e = Client::start_with(bin, Path::new(""), &auth, 2, &["--debug-admin"]);
        for flags in [0, SEQUENCED, 255] {
            let r = e.call(CLUSTER, flags, 0, ObjectId::NULL, 0, &[]);
            assert_eq!((r.status, r.result), (Status::Ok, vec![0; 24 + 4096]), "{name}: {flags}");
        }
        e.entry = 1;
        let far = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"", b"")).id;
        e.entry = 0;
        let mut expecting = exec(OP_DEPOSIT, far, &amount_args(1, 1));
        expecting[40] = 9;
        let mut delete = exec(0, ObjectId::new(far.hi, far.lo + (1 << 40)), &[]);
        delete[4] = DELETE;
        let long = exec(OP_TRANSFER, far, &transfer_args(far, 1, 1));
        let batched = exec(OP_DEPOSIT, far, &amount_args(1, 1));
        [lookup("nobody", 1), expecting, delete, long, batched].map(|f| {
            assert_eq!(e.admin("DEBUG STALL 1 700"), "OK");
            let mut c = e.conns[0].try_clone().unwrap();
            let send = std::thread::spawn(move || c.write_all(&f.repeat(3000)).unwrap());
            let refused = answers(&mut e.conns[0], 3000).iter().filter(|a| a.1 == 9).count();
            send.join().unwrap();
            (refused, ["gather_overloaded", "refused_waiter", "refused_ring"].map(|k| settled(&e, &format!("s0.{k}"))))
        })
    };
    let [c, r] = [(&*cxx, "c"), (Path::new(RUST), "r")].map(|(bin, name)| one(bin, name));
    assert_eq!(c, r);
    assert!(c[0].1[0] > 0 && c[3].0 > 0);
}

/// `--session-ttl-s`: a session nobody used for that long goes with the next checkpoint, but not before the server
/// itself has run that long. A request in it is then refused, not run as new.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn sessions_expire_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("expire-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let one = |bin: &Path, name: &str| {
        let dir = w.path().join(name);
        let start = |ttl| Client::start_with(bin, &dir, &auth, 2, &["--checkpoint-s", "0.2", "--session-ttl-s", ttl]);
        let mut e = start("0");
        let id = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"", b"")).id;
        let [idle, used] = [(); 2].map(|_| e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id);
        let deposit = |e: &mut Client, session, n| {
            e.call(EXEC, SEQUENCED, OP_DEPOSIT, id, 0, &numbered(session, n, &amount_args(1, 1)))
        };
        assert_eq!(deposit(&mut e, idle, 1).status, Status::Ok);
        std::thread::sleep(Duration::from_millis(3500));
        assert!(e.fact("HEALTH", "ckpt_done") > 3);
        assert!(deposit(&mut e, idle, 1).replayed);
        drop(e);
        let mut e = start("2");
        let begun = Instant::now();
        // A read of the session itself: of the wrong type while it is there.
        let there = |e: &mut Client, id| match e.call(EXEC, 0, OP_GET, id, 0, &[]).status {
            Status::TypeMismatch => true,
            Status::NotFound => false,
            s => panic!("{s:?}"),
        };
        let mut n = 0;
        while there(&mut e, idle) {
            n += 1;
            assert_eq!(deposit(&mut e, used, n).status, Status::Ok);
            assert!(begun.elapsed() < Duration::from_secs(10), "{name}: never expired");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(begun.elapsed() > Duration::from_millis(1500), "{name}: gone after {:?}", begun.elapsed());
        assert_eq!(deposit(&mut e, idle, 1).status, Status::SessionExpired);
        assert_eq!(deposit(&mut e, idle, 2).status, Status::SessionExpired);
        assert_eq!(e.call(DELETE, 0, 0, used, 0, &[]).status, Status::UnknownOp);
        assert_eq!(deposit(&mut e, used, n + 1).status, Status::Ok);
        drop(e);
        (id, idle, used, n + 1, dir)
    };
    let mut a = [std::thread::scope(|s| {
        let both = [(&*cxx, "c"), (Path::new(RUST), "r")].map(|(bin, name)| s.spawn(move || one(bin, name)));
        both.map(|t| t.join().unwrap())
    })];
    // Each goes on from the other's directory.
    for ((id, idle, used, n, dir), bin) in a[0].iter_mut().zip([Path::new(RUST), &*cxx]) {
        let mut e = Client::start(bin, dir, &auth, 2);
        let mut deposit = |session, n| {
            let r = e.call(EXEC, SEQUENCED, OP_DEPOSIT, *id, 0, &numbered(session, n, &amount_args(1, 1)));
            (r.status, r.replayed)
        };
        assert_eq!(deposit(*idle, 2), (Status::SessionExpired, false));
        assert_eq!(deposit(*used, *n), (Status::Ok, true));
        assert_eq!(e.call(EXEC, 0, OP_GET_BALANCE, *id, 0, &[]).version, 2 + *n);
    }
}

/// The time of day jumps an hour ahead just after the start: no session goes before the server has run for the time to
/// live. Afterwards one that nobody used since the jump does.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_clock_step_ends_no_session_early_as_in_the_cxx_engine() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("step-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    for (bin, name) in [(&*cxx, "c"), (Path::new(RUST), "r")] {
        let sh = preloaded(w.path(), "step_clock.c", bin);
        let step = sh.with_extension("step");
        let flags = ["--checkpoint-s", "0.1", "--session-ttl-s", "2"];
        let mut e = Client::start_with(&sh, &w.path().join(name), &auth, 1, &flags);
        let started = Instant::now();
        let id = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"", b"")).id;
        let [idle, used] = [(); 2].map(|_| e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id);
        std::fs::File::create(&step).unwrap().set_len(3600).unwrap();
        let mut deposit = |session| {
            let r = e.call(EXEC, SEQUENCED, OP_DEPOSIT, id, 0, &numbered(session, 1, &amount_args(1, 1)));
            (r.status, r.replayed)
        };
        assert_eq!(deposit(used), (Status::Ok, false));
        std::thread::sleep(Duration::from_millis(1500).saturating_sub(started.elapsed()));
        assert_eq!(deposit(used), (Status::Ok, true));
        let done = e.fact("HEALTH", "ckpt_done");
        assert!(done > 3 && e.call(EXEC, 0, OP_GET, idle, 0, &[]).status == Status::TypeMismatch, "{name} {done}");
        while e.call(EXEC, 0, OP_GET, idle, 0, &[]).status == Status::TypeMismatch {
            assert!(started.elapsed() < Duration::from_secs(10), "{name}: the step did not reach the server");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A numbered create that is refused, or a repeat, uses up an ID in both engines: the next one shows it.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn numbered_creates_leave_the_same_gaps() {
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("gaps-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let args = create_args(5, 1, b"", b"");
    let both = [&*cxx, Path::new(RUST)].map(|bin| {
        let mut e = Client::start(bin, Path::new(""), &auth, 1);
        let session = e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id;
        let first = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &args).id;
        let mut seen = Vec::new();
        let mut last = first.lo;
        for near in [ObjectId::NULL, first] {
            // The first of them runs only the first time.
            for (session, n, near, args) in [
                (session, 1, ObjectId::NULL, &args[..]),
                (ObjectId::new(9, 9), 1, near, &args),
                (session, 0, near, &args),
                (session, 1, near, &args),
                (session, 2, ObjectId::NULL, &args),
                (session, 1, near, &args),
                (session, 2, near, &args[1..]),
                (session, 3, ObjectId::NULL, &[]),
            ] {
                let r = e.call(CREATE, SEQUENCED, TYPE_ID, near, 0, &numbered(session, n, args));
                let next = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(5, 1, b"", b"")).id.lo;
                seen.push((r.status, r.replayed, r.id.is_null(), next - last));
                last = next;
            }
        }
        // Refused because the object it should be near is another shard's: as many as it takes to find a place there.
        let mut e = Client::start(bin, Path::new(""), &auth, 2);
        let ids = [0, 1].map(|s| {
            e.entry = s;
            e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &args).id
        });
        let r = e.call(CREATE, SEQUENCED, TYPE_ID, ids[0], 0, &numbered(ids[0], 1, &args));
        let next = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &args).id.lo;
        assert_eq!((r.status, next - ids[1].lo > 20), (Status::NotOwner, true));
        seen
    });
    assert_eq!(both[0], both[1]);
    assert!(both[0].iter().all(|s| s.3 == 2), "{both:?}");
}

/// Clients pipeline numbered deposits while the server is killed over and over, and at times replaced with the other
/// engine. Each sends again, with the same numbers, what it has no answer to. Every deposit is made once.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn numbered_requests_run_once_across_kills_and_engines() {
    const WINDOW: u64 = 64;
    let _one = ONE.lock();
    let cxx = cxx_bin();
    let w = TestDir::new("once-w");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let dir = w.path().join("data");
    let mut rng = Rng(seed());
    // Of each client: its shard, account and session, the next number without an answer, and the highest sent.
    let mut clients: Vec<(usize, ObjectId, ObjectId, u64, u64)> = Vec::new();
    let (mut replays, mut old) = (0, 0);
    for round in 0..16 {
        let bin = if round % 4 == 1 { &*cxx } else { Path::new(RUST) };
        let mut e = Client::start_with(bin, &dir, &auth, 2, &["--checkpoint-s", "0.05"]);
        while clients.len() < 6 {
            e.entry = clients.len() % 2;
            let id = e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(0, 1, b"", b"")).id;
            clients.push((e.entry, id, e.call(OPEN, 0, 0, ObjectId::NULL, 0, &[]).id, 1, 0));
        }
        let ports: Vec<_> = e.conns.iter().map(|c| c.peer_addr().unwrap()).collect();
        let life = Duration::from_millis(5 + rng.below(150));
        std::thread::scope(|s| {
            let all: Vec<_> = clients
                .iter_mut()
                .map(|(shard, id, session, next, sent)| {
                    let to = ports[*shard];
                    s.spawn(move || -> [u64; 2] {
                        let mut c = TcpStream::connect(to).unwrap();
                        let frame = |n: u64| {
                            let mut f = in_session(*session, n, OP_DEPOSIT, *id, &amount_args(n as i64, 1));
                            f[16..24].copy_from_slice(&n.to_le_bytes());
                            f
                        };
                        let (mut again, from) = ([0; 2], *next);
                        let first: Vec<u8> = (from..from + WINDOW).flat_map(frame).collect();
                        let before = *sent;
                        *sent = (*sent).max(from + WINDOW - 1);
                        if c.write_all(&first).is_err() {
                            return again;
                        }
                        let mut a = [0; 48 + 16];
                        loop {
                            if c.read_exact(&mut a[..48]).is_err() {
                                return again;
                            }
                            let len = u32_at(&a, 0) as usize;
                            if c.read_exact(&mut a[48..len]).is_err() {
                                return again;
                            }
                            assert_eq!(u64::from_le_bytes(a[16..24].try_into().unwrap()), *next, "out of order");
                            let replayed = a[5] & RESP_REPLAYED != 0;
                            match (a[6], replayed) {
                                (0, false) => {}
                                (0, true) => again[0] += 1,
                                (13, true) => again[1] += 1,
                                s => panic!("number {next}: {s:?}"),
                            }
                            assert!(!replayed || *next <= before, "number {next} is new");
                            *next += 1;
                            *sent = (*sent).max(*next + WINDOW - 1);
                            if c.write_all(&frame(*next + WINDOW - 1)).is_err() {
                                return again;
                            }
                        }
                    })
                })
                .collect();
            std::thread::sleep(life);
            e.child.kill().unwrap();
            for t in all {
                let [r, o] = t.join().unwrap();
                (replays, old) = (replays + r, old + o);
            }
        });
    }
    let mut e = Client::start(&cxx, &dir, &auth, 2);
    let mut done = 0;
    for (shard, id, session, next, sent) in clients {
        e.entry = shard;
        for n in next..=sent {
            let r = e.call(EXEC, SEQUENCED, OP_DEPOSIT, id, 0, &numbered(session, n, &amount_args(n as i64, 1)));
            assert!(matches!(r.status, Status::Ok | Status::ReplayedOld), "number {n}: {r:?}");
        }
        let r = e.call(EXEC, 0, OP_GET_BALANCE, id, 0, &[]);
        assert_eq!((r.version, &r.result[..8]), (1 + sent, &(sent * (sent + 1) / 2).to_le_bytes()[..]), "of {sent}");
        done += sent;
    }
    eprintln!("{done} deposits, {replays} + {old} answered from a session");
    assert!(done > 1000 && replays > 0 && old > 0, "{done} {replays} {old}");
}
