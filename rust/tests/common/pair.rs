//! A primary and its standby as processes, and a client that keeps them busy.

use std::fs;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::account::*;
use snc_core::testdir::{TestDir, free_ports};
use snc_core::{ObjectId, Status, owner, recover, wal};

use super::cxx::{Authority, cxx_bin};
use super::wire::{ask, frame, read_resp};
use super::{Rng, seed};

pub const SHARDS: u16 = 2;
/// It goes on alone after 300 ms.
pub const ALONE: [&str; 3] = ["--replica-timeout-ms", "300", "--accept-acked-write-loss"];
pub const NEVER_ALONE: [&str; 2] = ["--replica-timeout-ms", "0"];

pub fn rust_bin() -> PathBuf {
    env!("CARGO_BIN_EXE_snc_rs_server").into()
}

pub struct Node {
    pub child: Child,
    pub port: u16,
    pub dir: PathBuf,
}

impl Node {
    pub fn spawn(bin: &Path, dir: &Path, port: u16, auth: &Authority, flags: &[&str], env: &[(&str, String)]) -> Node {
        let log = fs::OpenOptions::new().create(true).append(true).open(dir.with_extension("log")).unwrap();
        let child = Command::new(bin)
            .args(["--shards", &SHARDS.to_string(), "--port", &port.to_string()])
            .args(["--admin-port", &(port + SHARDS).to_string(), "--data-dir"])
            .arg(dir)
            .args(["--leases", &format!("127.0.0.1:{}", auth.port), "--lease-authority", &auth.id])
            .args(flags)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        Node { child, port, dir: dir.into() }
    }

    pub fn up(mut self) -> Node {
        for _ in 0..800 {
            if self.answers() {
                return self;
            }
            assert!(!self.gone(), "{}", self.log());
            sleep(Duration::from_millis(25));
        }
        panic!("not up: {}", self.log());
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn gone(&mut self) -> bool {
        self.child.try_wait().unwrap().is_some()
    }

    /// It answers.
    pub fn answers(&self) -> bool {
        TcpStream::connect(("127.0.0.1", self.port + SHARDS)).is_ok()
    }

    pub fn log(&self) -> String {
        fs::read_to_string(self.dir.with_extension("log")).unwrap()
    }

    pub fn status(&self, want: &str) -> bool {
        ask(self.port + SHARDS, "STATUS").split_whitespace().any(|w| w == want)
    }

    pub fn rss_mib(&self) -> u64 {
        let s = fs::read_to_string(format!("/proc/{}/status", self.child.id())).unwrap();
        let kib = s.lines().find_map(|l| l.strip_prefix("VmRSS:")).unwrap().trim().trim_end_matches(" kB");
        kib.parse::<u64>().unwrap() >> 10
    }
}

pub fn signal(n: &Node, how: &str) {
    let pid = n.child.id();
    assert!(Command::new("kill").args([how, &pid.to_string()]).status().unwrap().success());
    // On a busy machine some threads run on for a moment.
    let runs = |t: fs::DirEntry| !fs::read_to_string(t.path().join("stat")).unwrap().contains(") T ");
    while how == "-STOP" && fs::read_dir(format!("/proc/{pid}/task")).unwrap().any(|t| runs(t.unwrap())) {
        sleep(Duration::from_millis(1));
    }
}

/// What its threads have used, in hundredths of a second.
pub fn cpu(n: &Node) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{}/stat", n.child.id())).unwrap();
    let f: Vec<&str> = stat.rsplit(')').next().unwrap().split_whitespace().collect();
    f[11].parse::<u64>().unwrap() + f[12].parse::<u64>().unwrap()
}

impl Drop for Node {
    fn drop(&mut self) {
        self.kill();
    }
}

/// A primary's port and its standby's, with the standby's links above them.
pub struct Pair {
    pub work: TestDir,
    pub auth: Authority,
    pub ports: [u16; 2],
    pub links: u16,
    /// The primary's program.
    pub bin: PathBuf,
}

impl Pair {
    pub fn new(tag: &str, bin: PathBuf) -> Pair {
        let work = TestDir::new(tag);
        fs::create_dir_all(work.path()).unwrap();
        let auth = Authority::start(&cxx_bin(), &work.path().join("witness"));
        Pair { work, auth, ports: [free_ports(SHARDS + 1), free_ports(SHARDS + 1)], links: free_ports(SHARDS), bin }
    }

    pub fn primary(&self, flags: &[&str]) -> Node {
        let to = format!("127.0.0.1:{}", self.links);
        let mut all = if flags.is_empty() { vec![] } else { vec!["--replica-of", &to] };
        all.extend(flags);
        Node::spawn(&self.bin, &self.work.path().join("p"), self.ports[0], &self.auth, &all, &[]).up()
    }

    pub fn standby(&self, bin: &Path, flags: &[&str], env: &[(&str, String)]) -> Node {
        // Recovering it instead would race its checkpoints.
        let sb = fs::read(self.work.path().join("p/superblock.a")).unwrap();
        let (links, uuid) = (self.links.to_string(), sb[24..40].iter().map(|b| format!("{b:02x}")).collect::<String>());
        let all = [&["--standby", &links, "--space-uuid", &uuid][..], flags].concat();
        Node::spawn(bin, &self.work.path().join("s"), self.ports[1], &self.auth, &all, env)
    }
}

/// A client with a session on each shard and what it created.
pub struct Client {
    pub conns: Vec<TcpStream>,
    pub rng: Rng,
    pub ids: Vec<ObjectId>,
    pub sessions: Vec<(ObjectId, u64)>,
}

impl Client {
    pub fn new(p: &Node) -> Client {
        let to = |s| TcpStream::connect(("127.0.0.1", p.port + s)).unwrap();
        let conns: Vec<_> = (0..SHARDS).map(to).collect();
        conns.iter().for_each(|c| c.set_read_timeout(Some(Duration::from_secs(30))).unwrap());
        let mut c = Client { conns, rng: Rng(seed()), ids: Vec::new(), sessions: Vec::new() };
        c.sessions = (0..SHARDS).map(|s| (c.one(s, frame(7, 0, 0, 0, ObjectId::NULL, 0, &[])), 0)).collect();
        c
    }

    pub fn one(&mut self, shard: u16, f: Vec<u8>) -> ObjectId {
        std::io::Write::write_all(&mut self.conns[usize::from(shard)], &f).unwrap();
        let r = read_resp(&mut self.conns[usize::from(shard)]);
        assert_eq!(r.status, Status::Ok as u16, "{r:?}");
        r.id
    }

    /// Requests sent together, of every kind that writes; a delete of an account with money in it is refused.
    pub fn burst(&mut self, requests: usize) {
        let mut sent = Vec::new();
        for i in 0..requests {
            let any = |c: &mut Client| c.ids[c.rng.below(c.ids.len() as u64) as usize];
            let at = self.rng.below(SHARDS.into()) as usize;
            let kind = if self.ids.len() < 20 { 0 } else { self.rng.below(12) };
            let (mut kind_flags, mut op, mut to, mut args) = ((1, 0), OP_DEPOSIT, ObjectId::NULL, Vec::new());
            match kind {
                0 => (kind_flags.0, op, args) = (2, TYPE_ID, create_args(self.rng.below(2) as i64, 1, b"a@b", b"n")),
                1 => (kind_flags.0, op, to) = (3, 0, any(self)),
                2..=5 => {
                    (op, to) = (OP_TRANSFER, any(self));
                    let other = any(self);
                    args = [&other.to_bytes()[..], &amount_args(1, 1)].concat();
                }
                6 => (op, to, args) = (OP_WITHDRAW, any(self), amount_args(1, 1).to_vec()),
                _ => (to, args) = (any(self), amount_args(1 + self.rng.below(9) as i64, 1).to_vec()),
            }
            if kind > 1 && self.rng.chance(50) {
                let (session, last) = &mut self.sessions[usize::from(owner(to, SHARDS))];
                *last += 1;
                kind_flags.1 = 4;
                args = [&session.to_bytes()[..], &last.to_le_bytes(), &args].concat();
            }
            let f = frame(kind_flags.0, kind_flags.1, op, i as u64, to, 0, &args);
            std::io::Write::write_all(&mut self.conns[at], &f).unwrap();
            sent.push((at, kind == 0));
        }
        for (at, creates) in sent {
            let r = read_resp(&mut self.conns[at]);
            if creates && r.status == Status::Ok as u16 {
                self.ids.push(r.id);
            }
        }
    }
}

pub type Logged = (u64, u16, u32, ObjectId, u64, bool, Vec<u8>);

/// Each stream's records from its first segment on.
pub fn logs(dir: &Path) -> Option<Vec<Vec<Logged>>> {
    let uuid = snc_core::recover(dir).ok()?.2.uuid;
    (0..SHARDS)
        .map(|s| {
            let mut all = Vec::new();
            wal::scan(dir, s, &uuid, *wal::segments(dir, s).ok()?.first()?, |r| {
                let kind = r.rec_type as u16;
                all.push((r.lsn, kind, r.type_id, r.id, r.version, r.group_next, r.payload.to_vec()));
            })
            .ok()?;
            Some(all)
        })
        .collect()
}

/// How far each shard's disk is.
pub fn on_disk(n: &Node) -> Vec<String> {
    let all = ask(n.port + SHARDS, "GAUGES");
    all.split_whitespace().filter(|g| g.contains("wal_durable_lsn=")).map(str::to_owned).collect()
}

/// It will write no more of its own accord: no transfer is open, and then (one that bounced leaves nothing open) all is
/// on its disk.
fn at_rest(p: &Node) -> bool {
    ask(p.port + SHARDS, "AUDIT").split_whitespace().nth(3) == Some("0")
        && ask(p.port + SHARDS, "RESOURCES").contains(" wal_undurable=0 ")
}

/// Waits until the standby holds the primary's log to its end, and says what both hold.
pub fn settled(p: &Node, s: &Node) -> Vec<Vec<Logged>> {
    let start = Instant::now();
    let mut before = Vec::new();
    loop {
        let rests = at_rest(p);
        let (of_p, of_s) = (on_disk(p), on_disk(s));
        assert_eq!(of_p.len(), usize::from(SHARDS));
        // Reading the logs takes long.
        let same = rests && of_p == of_s && of_p == before && p.status("live=2") && s.status("live=2");
        if same
            && let (Some(all), Some(of_s)) = (logs(&p.dir), logs(&s.dir))
            && all == of_s
        {
            return all;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{of_p:?} {of_s:?}: {} {}", p.log(), s.log());
        before = of_p;
        sleep(Duration::from_millis(50));
    }
}

/// The objects a start would serve.
pub fn objects(dir: &Path) -> Vec<(ObjectId, u64, Vec<u8>)> {
    let mut all: Vec<_> = recover(dir).unwrap().0.into_iter().map(|(id, o)| (id, o.version, o.payload)).collect();
    all.sort();
    all
}

pub fn ends(dir: &Path) -> Vec<u64> {
    recover(dir).unwrap().1.iter().map(|e| e.next_lsn).collect()
}

/// The same by what they say: a checkpoint can take away what is being read.
pub fn settled_ends(p: &Node, s: &Node) -> Vec<u64> {
    let start = Instant::now();
    let mut before = Vec::new();
    loop {
        let (rests, of) = (at_rest(p), on_disk(p));
        if rests && !of.is_empty() && of == before && of == on_disk(s) && p.status("live=2") {
            return of.iter().map(|g| g.rsplit('=').next().unwrap().parse::<u64>().unwrap() + 1).collect();
        }
        assert!(start.elapsed() < Duration::from_secs(60), "never the same: {of:?} {:?} {}", on_disk(s), s.log());
        before = of;
        sleep(Duration::from_millis(50));
    }
}
