//! The witness's ballot code against the C++ witness's: `SNC_CXX_WITNESS=.../snc_witness cargo test
//! --release --test witness -- --ignored`. Seeds: SNC_SEED.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use snc_core::testdir::{TestDir, free_ports};
use snc_core::witness::net::{ask, read_line, write_line};
use snc_core::witness::{Line, paxos::Node};

#[path = "common/mod.rs"]
mod common;
use common::{Rng, seed};

const RUST: &str = env!("CARGO_BIN_EXE_snc_rs_witness");

const TIMEOUT: Duration = Duration::from_secs(4);

fn cxx() -> String {
    std::env::var("SNC_CXX_WITNESS").expect("SNC_CXX_WITNESS: path of the C++ snc_witness")
}

struct Proc {
    binary: String,
    args: Vec<String>,
    state: PathBuf,
    at: SocketAddrV4,
    child: Option<Child>,
}

impl Proc {
    fn start(&mut self) {
        let mut c = Command::new(&self.binary);
        c.args(&self.args).stdout(Stdio::null());
        if !self.state.exists() {
            c.args(["--new-state", "1"]);
        }
        self.child = Some(c.spawn().unwrap());
        let end = Instant::now() + Duration::from_secs(10);
        while self.ask(b"READ up").is_none() {
            let exited = self.child.as_mut().unwrap().try_wait().unwrap();
            assert!(exited.is_none() && Instant::now() < end, "{} did not start: {exited:?}", self.binary);
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn kill(&mut self) {
        let mut c = self.child.take().unwrap();
        c.kill().unwrap();
        c.wait().unwrap();
    }

    fn ask(&self, line: &[u8]) -> Option<Vec<u8>> {
        ask(self.at, line, Duration::from_secs(5)).ok()
    }

    /// The state file's lines, without machines that hold nothing: C++ also keeps those it was only asked about.
    fn file(&self) -> BTreeMap<Vec<u8>, Vec<Vec<u8>>> {
        let mut out = BTreeMap::<_, Vec<_>>::new();
        for l in std::fs::read(&self.state).unwrap().split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            let machine = l.split(|b| *b == b' ').nth(1).unwrap();
            out.entry(machine.to_vec()).or_default().push(l.to_vec());
        }
        out.retain(|m, l| {
            let empty = [("chosen ", " 0 -"), ("open ", " 1"), ("promised ", " 0"), ("accepted ", " 0 0 -")];
            *l != empty.map(|(key, value)| [key.as_bytes(), m, value.as_bytes()].concat())
        });
        out
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if self.child.is_some() {
            self.kill();
        }
    }
}

/// One group with a witness per binary, on loopback addresses no other test uses.
fn group(dir: &TestDir, binaries: &[String]) -> Vec<Proc> {
    group_with(dir, binaries, &[])
}

fn group_with(dir: &TestDir, binaries: &[String], flags: &[&str]) -> Vec<Proc> {
    std::fs::create_dir_all(dir.path()).unwrap();
    static GROUPS: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    let ip = Ipv4Addr::new(127, 1 + (pid >> 8) as u8 % 200, pid as u8, 1 + GROUPS.fetch_add(1, SeqCst) as u8 % 200);
    let n = binaries.len() as u16;
    let first = free_ports(n);
    let ports: Vec<_> = (first..first + n).collect();
    let peers = ports.iter().map(|p| format!("{ip}:{p}")).collect::<Vec<_>>().join(",");
    let one = |(i, b): (usize, &String)| {
        let state = dir.path().join(format!("w{i}"));
        let args = [
            ("--port", ports[i].to_string()),
            ("--host", ip.to_string()),
            ("--id", i.to_string()),
            ("--peers", peers.clone()),
            ("--state", state.display().to_string()),
            ("--debug", "1".into()),
        ];
        let flags = flags.iter().map(|f| f.to_string());
        let args = args.into_iter().flat_map(|(k, v)| [k.to_string(), v]).chain(flags).collect();
        Proc { binary: b.clone(), args, state, at: SocketAddrV4::new(ip, ports[i]), child: None }
    };
    let mut group: Vec<_> = binaries.iter().enumerate().map(one).collect();
    group.iter_mut().for_each(Proc::start);
    group
}

/// Both acceptors get one random schedule of Paxos messages and restarts: every reply and the state file
/// are the same.
#[test]
#[ignore]
fn acceptors_answer_one_random_schedule_alike() {
    let mut rng = Rng(seed());
    let (dc, dr) = (TestDir::new("wit-c"), TestDir::new("wit-r"));
    let mut cxx = group(&dc, &[cxx()]).remove(0);
    let mut rust = group(&dr, &[RUST.into()]).remove(0);
    const MACHINES: [&str; 5] = ["ha/0", "placement", "leases", "debug/x", "5"];
    const BODIES: [&[u8]; 7] = [b"-", b"a", b"b c", b"trailing  ", b"\ttab", b"", b"\xff\xfe\x00"];
    let mut top = [0u64; MACHINES.len()];
    let mut seen = HashMap::<Vec<u8>, u32>::new();
    // C++ keeps a value learned under "NO behind" in memory only until its next save.
    let mut unsaved = false;
    for step in 0..6000 {
        if rng.below(40) == 0 {
            if std::mem::take(&mut unsaved) {
                let save = format!("COMMIT save {} x", step + 1).into_bytes();
                assert_eq!(cxx.ask(&save), rust.ask(&save));
            }
            assert_eq!(cxx.file(), rust.file(), "step {step}");
            if rng.chance(20) {
                for p in [&mut cxx, &mut rust] {
                    p.kill();
                    p.start();
                }
            }
        }
        let k = rng.below(MACHINES.len() as u64) as usize;
        let version = (top[k] + rng.below(4)).saturating_sub(1);
        let (m, ballot) = (MACHINES[k], rng.below(12));
        let body = BODIES[rng.below(7) as usize];
        let (head, version) = match rng.below(20) {
            0..2 => (format!("READ {m}"), None),
            2..10 => (format!("PREPARE {m} {} {ballot} {version} ", version + 1), Some(version)),
            10..18 => (format!("ACCEPT {m} {0} {ballot} {0} ", version + 1), Some(version)),
            18 => (format!("COMMIT {m} {version} "), Some(version)),
            // Two versions that do not fit, and a missing machine.
            _ => (["PREPARE x 3 9 1 ", "ACCEPT x 3 9 2 ", "COMMIT "][rng.below(3) as usize].to_string(), None),
        };
        top[k] = top[k].max(version.unwrap_or(0));
        let line = [head.as_bytes(), body].concat();
        let (c, r) = (cxx.ask(&line), rust.ask(&line));
        let text = |b: &Option<Vec<u8>>| b.as_ref().map(|b| b.escape_ascii().to_string());
        assert_eq!(text(&c), text(&r), "seed {:#x} step {step}: {}", seed(), line.escape_ascii());
        unsaved |= c.as_deref() == Some(b"NO behind");
        let kind = c.unwrap().split(|b| *b == b' ').next().unwrap().to_vec();
        *seen.entry(kind).or_default() += 1;
    }
    for reply in ["STATE", "PROMISE", "ACCEPTED", "NACK", "LATE", "NO", "OK"] {
        assert!(seen.get(reply.as_bytes()).is_some_and(|n| *n >= 50), "{reply} not exercised: {seen:?}");
    }
}

/// A proposer among two C++ acceptors, all three first put into one random state, with one of them or two
/// down in the later cases: the C++ and the Rust proposer decide the same.
#[test]
#[ignore]
fn proposers_decide_alike() {
    let mut rng = Rng(seed());
    let (dc, dr) = (TestDir::new("wit-pc"), TestDir::new("wit-pr"));
    let mut groups = [group(&dc, &[cxx(), cxx(), cxx()]), group(&dr, &[RUST.into(), cxx(), cxx()])];
    let mut adopted = 0;
    let mut newest = 0;
    for case in 0..122 {
        if case == 60 || case == 120 {
            groups.iter_mut().for_each(|g| drop(g.pop()));
        }
        let up = groups[0].len() as u64;
        let linear = case % 2 == 0;
        let (machine, base) = if linear { ("placement".into(), newest) } else { (format!("debug/{case}"), 0) };
        let base = base + rng.below(3);
        let mut setup = Vec::new();
        for w in 0..up {
            // An instance is only opened by a majority that learned the one before it.
            let accepts = rng.chance(60);
            if accepts || rng.chance(50) {
                setup.push((w, format!("COMMIT {machine} {base} base{base}")));
            }
            if accepts {
                let ballot = 1 + rng.below(9);
                setup.push((w, format!("ACCEPT {machine} {0} {ballot} {0} at{ballot}", base + 1)));
            }
        }
        let ask = if linear { "PLACEMENT SYNC".into() } else { format!("DEBUG PROPOSE {machine} mine") };
        let mut outcome = groups.iter().map(|g| {
            for (w, line) in &setup {
                g[*w as usize].ask(line.as_bytes()).unwrap();
            }
            let text = |r: Vec<u8>| String::from_utf8(r).unwrap();
            // Which ballots it took is the clock's business, not the decision's.
            let reply = text(g[0].ask(ask.as_bytes()).unwrap());
            let reply = reply.split(" ballots=").next().unwrap().to_string();
            (reply, g.iter().map(|w| text(w.ask(format!("READ {machine}").as_bytes()).unwrap())).collect::<Vec<_>>())
        });
        let (c, r) = (outcome.next().unwrap(), outcome.next().unwrap());
        assert_eq!(c, r, "seed {:#x} case {case} ({up} up): {ask} after {setup:?}", seed());
        assert_eq!(up == 1, c.0 == "NO no quorum", "case {case}: {}", c.0);
        adopted += u32::from(c.1.iter().any(|v| v.contains(" at")) || c.0 == format!("OK v={}", base + 2));
        if linear && up > 1 {
            newest = c.0.split(' ').nth(1).unwrap().parse().unwrap();
        }
    }
    assert!(adopted >= 40, "only {adopted} cases adopted an accepted value");
}

/// Runs `client` on four threads until 8 seconds of killing and restarting one witness after another end.
fn under_kills(group: Vec<Proc>, rng: &mut Rng, client: impl Fn(u64, Rng, &AtomicBool) + Sync) {
    let mut group = group;
    let stop = AtomicBool::new(false);
    let mut kills = 0;
    thread::scope(|s| {
        for c in 0..4 {
            let (rng, client, stop) = (Rng(rng.next()), &client, &stop);
            s.spawn(move || client(c, rng, stop));
        }
        let end = Instant::now() + Duration::from_secs(8);
        while Instant::now() < end {
            thread::sleep(Duration::from_millis(rng.below(150)));
            let p = &mut group[rng.below(3) as usize];
            p.kill();
            thread::sleep(Duration::from_millis(rng.below(100)));
            p.start();
            kills += 1;
        }
        stop.store(true, SeqCst);
    });
    assert!(kills >= 20, "{kills} kills");
}

/// Clients change the placement through mixed witnesses while one after another is killed and restarted
/// and announcements are lost: no version ever has two values, and a read never misses an answered change.
fn one_value_per_version(binaries: [String; 3], rng: &mut Rng) {
    let dir = TestDir::new("wit-mix");
    let group = group(&dir, &binaries);
    let at: Vec<_> = group.iter().map(|p| p.at).collect();
    let values = Mutex::new(BTreeMap::<u64, Vec<u8>>::new());
    let (newest_ok, changes) = (AtomicU64::new(0), AtomicU64::new(0));
    let saw = |version: u64, body: &[u8]| {
        let mut v = values.lock().unwrap();
        let first = v.entry(version).or_insert_with(|| body.to_vec());
        assert_eq!(
            first.escape_ascii().to_string(),
            body.escape_ascii().to_string(),
            "two values at version {version}"
        );
    };
    let value = |r: &[u8]| {
        let r = r.strip_prefix(b"STATE ")?.to_vec();
        let sp = r.iter().position(|b| *b == b' ')?;
        Some((str::from_utf8(&r[..sp]).ok()?.parse::<u64>().ok()?, r[sp + 1..].to_vec()))
    };
    assert_eq!(ask(at[0], b"PLACEMENT INIT first", TIMEOUT).unwrap(), b"OK");
    under_kills(group, rng, |c, mut rng, stop| {
        for n in 0.. {
            if stop.load(SeqCst) {
                break;
            }
            let floor = newest_ok.load(SeqCst);
            let Ok(r) = ask(at[rng.below(3) as usize], b"PLACEMENT SYNC", TIMEOUT) else { continue };
            let Some((version, body)) = value(&r) else { continue };
            assert!(version >= floor, "read version {version} after version {floor} was answered");
            saw(version, &body);
            let mine = format!("client {c} change {n}");
            let w = at[rng.below(3) as usize];
            if rng.chance(20) {
                let _ = ask(w, b"DEBUG SKIP-COMMIT 1", TIMEOUT);
            }
            if ask(w, format!("PLACEMENT CAS {version} {mine}").as_bytes(), TIMEOUT).is_ok_and(|r| r == b"OK") {
                saw(version + 1, mine.as_bytes());
                newest_ok.fetch_max(version + 1, SeqCst);
                changes.fetch_add(1, SeqCst);
            }
            for w in &at {
                if let Some((v, b)) = ask(*w, b"READ placement", TIMEOUT).ok().and_then(|r| value(&r)) {
                    saw(v, &b);
                }
            }
        }
    });
    let changes = changes.into_inner();
    println!("{changes} changes answered, {} versions seen", values.lock().unwrap().len());
    assert!(changes >= 20, "{changes} changes");
}

/// The same with lease blocks: no lease is granted twice, and the authority keeps one identity.
fn blocks_disjoint(binaries: [String; 3], rng: &mut Rng) {
    let dir = TestDir::new("wit-lease");
    let group = group(&dir, &binaries);
    let at: Vec<_> = group.iter().map(|p| p.at).collect();
    let grants = Mutex::new(Vec::new());
    under_kills(group, rng, |_, mut rng, stop| {
        while !stop.load(SeqCst) {
            let w = at[rng.below(3) as usize];
            if rng.chance(20) {
                let _ = ask(w, b"DEBUG SKIP-COMMIT 1", TIMEOUT);
            }
            let count = 1 + rng.below(3);
            let line = if rng.chance(20) { "LEASES ID".into() } else { format!("LEASES TAKE {count}") };
            let Ok(r) = ask(w, line.as_bytes(), TIMEOUT) else { continue };
            let r = String::from_utf8(r).unwrap();
            match r.split(' ').collect::<Vec<_>>()[..] {
                ["BLOCK", lo, hi, id] => {
                    let (lo, hi) = (lo.parse::<u64>().unwrap(), hi.parse::<u64>().unwrap());
                    assert_eq!(hi, lo + count);
                    grants.lock().unwrap().push((lo, hi, id.to_string()));
                }
                ["ID", id] => grants.lock().unwrap().push((0, 0, id.to_string())),
                _ => assert_eq!(r, "NO no quorum"),
            }
        }
    });
    let mut grants = grants.into_inner().unwrap();
    println!("{} grants answered", grants.len());
    grants.sort();
    assert!(grants.len() >= 20);
    assert!(grants.iter().all(|g| g.2 == grants[0].2), "two identities");
    grants.retain(|g| g.1 != 0);
    assert!(grants[0].0 >= 1 << 32);
    assert!(grants.windows(2).all(|g| g[0].1 <= g[1].0), "a lease was granted twice: {grants:?}");
}

#[test]
#[ignore]
fn mixed_witnesses_grant_no_lease_twice() {
    let mut rng = Rng(seed());
    let (c, r) = (cxx(), RUST.to_string());
    blocks_disjoint([c.clone(), r.clone(), c.clone()], &mut rng);
    blocks_disjoint([r.clone(), c, r.clone()], &mut rng);
}

/// The same answer from the same lease state, also from states only an older or a broken writer leaves.
#[test]
#[ignore]
fn lease_blocks_continue_any_state_alike() {
    let (dc, dr) = (TestDir::new("wit-lc"), TestDir::new("wit-lr"));
    let both = [group(&dc, &[cxx()]).remove(0), group(&dr, &[RUST.into()]).remove(0)];
    let limit = (1u64 << 56) - 1;
    let known = "id 00000000000000ab";
    let states = [
        "-".to_string(),
        "next 5000000000".into(),
        "next 5000000000 by 77".into(),
        "next 5000000000 id 0000000000000000 by 77".into(),
        format!("next 5000000000 {known} by 77"),
        format!("next 5000000000 {known}"),
        format!("next {} {known} by 77", limit - 10),
        format!("next {} {known} by 77", limit - 9),
        format!("next {} {known} by 77", limit + 1),
        "last 5000000000".into(),
        "next x".into(),
    ];
    let mut tags = HashSet::new();
    let asks = ["TAKE 10", "ID", "TAKE 0", "TAKE 4294967296", "TAKE 4294967297", "TAKE", "TAKE x", "GIVE 1", ""];
    for (i, (state, what)) in states.iter().flat_map(|s| asks.iter().map(move |a| (s, a))).enumerate() {
        let version = 10 * (i + 1);
        let [c, r] = both.each_ref().map(|w| {
            w.ask(format!("COMMIT leases {version} {state}").as_bytes()).unwrap();
            let text = |r| String::from_utf8(r).unwrap();
            let reply = text(w.ask(format!("LEASES {what}").as_bytes()).unwrap());
            let after = text(w.ask(b"READ leases").unwrap());
            let id = reply.rsplit(' ').next().filter(|id| id.len() == 16).map(str::to_string);
            let (after, tag) = after.split_once(" by ").unwrap_or((&after, ""));
            if !reply.starts_with("NO") {
                assert!(tags.insert(tag.to_string()), "two rounds proposed one body: each could count as chosen");
            }
            // An identity chosen here is random.
            match id.filter(|id| !known.ends_with(id.as_str())) {
                Some(id) => (reply.replace(&id, "NEW"), after.replace(&id, "NEW")),
                None => (reply, after.to_string()),
            }
        });
        assert_eq!(c, r, "LEASES {what} from {state}");
    }
}

#[test]
#[ignore]
fn mixed_witnesses_choose_one_value_per_version() {
    let mut rng = Rng(seed());
    let (c, r) = (cxx(), RUST.to_string());
    one_value_per_version([c.clone(), r.clone(), c.clone()], &mut rng);
    one_value_per_version([r.clone(), c, r.clone()], &mut rng);
    one_value_per_version([r.clone(), r.clone(), r], &mut rng);
}

/// Readiness and SLOT requests to one witness of each kind, from the same decisions: the same answers and
/// the same decisions after.
#[test]
#[ignore]
fn readiness_is_decided_alike() {
    let mut rng = Rng(seed());
    let (dc, dr) = (TestDir::new("wit-hc"), TestDir::new("wit-hr"));
    // Nodes that do not exist, and no failover: only the requests decide.
    let flags =
        ["--group", "0=127.0.0.1:1,127.0.0.1:2", "--group", "3=127.0.0.1:3,127.0.0.1:4", "--failover-ms", "9999999"];
    let both = [(&dc, cxx()), (&dr, RUST.to_string())].map(|(d, b)| group_with(d, &[b], &flags).remove(0));
    let mut seen = HashMap::<String, u32>::new();
    let mut versions = [0u64; 2];
    for step in 0..4000 {
        let mut pick = |from: &[&str]| from[rng.below(from.len() as u64) as usize].to_string();
        let k = usize::from(pick(&["0", "3"]) == "3");
        let g = [0, 3][k];
        const SPACE: [&str; 6] = ["aa", "aa", "aa", "aa", "aa", "bb"];
        if step % 4 == 0 {
            let (s, t, d, p) = (pick(&SPACE), pick(&["4", "5", "5"]), pick(&["0", "1"]), pick(&["0", "1"]));
            let learned = format!("{s} {t} {d} {p}");
            let body = pick(&[&learned, &learned, &learned, &learned, &learned, &learned, "-", "- 0 0 0"]);
            versions[k] += 1 + pick(&["0", "1"]).parse::<u64>().unwrap();
            let line = format!("COMMIT ha/{g} {} {body}", versions[k]);
            both.iter().for_each(|w| drop(w.ask(line.as_bytes()).unwrap()));
        }
        let (s, t) = (pick(&SPACE), pick(&["4", "5", "5", "5", "5", "5", "5", "x"]));
        let named = format!(" {g}");
        let at = pick(&["", &named, &named, &named, &named, &named, " 1", " -1", " z"]);
        let after = pick(&["0", "1", "1", "1", "2"]).parse::<u64>().unwrap();
        let after = format!(" after={}", (versions[k] + 1).saturating_sub(after));
        let after = pick(&[&after, &after, &after, &after, &after, &after, "", " after=z"]);
        let line = match pick(&["READY", "READY", "READY", "NOTREADY", "DEGRADE", "SYNCED", "SLOT", "SLOT"]).as_str() {
            "SLOT" => {
                let node = pick(&[
                    "127.0.0.1:1",
                    "127.0.0.1:2",
                    "127.0.0.1:3",
                    "127.0.0.1:4",
                    "127.0.0.1:5",
                    "127.0.0.1:02",
                    "x",
                ]);
                format!("SLOT {s} {node}{}", if at.len() > 2 || at == " z" { "" } else { &at })
            }
            verb => format!("{verb} {s} {t}{at}{after}"),
        };
        let mut took = Vec::new();
        let [c, r] = both.each_ref().map(|w| {
            let text = |line: &str| String::from_utf8(w.ask(line.as_bytes()).unwrap()).unwrap();
            let asked = Instant::now();
            let reply = text(&line);
            took.push(asked.elapsed());
            [reply, text("READ ha/0"), text("READ ha/3")]
        });
        // After a save slower than a round's 300 ms, a proposer adopts its own value and takes one more version.
        assert_eq!(c, r, "seed {:#x} step {step}: {line}, answered in {took:?}", seed());
        versions = [1, 2].map(|i: usize| c[i].split(' ').nth(1).unwrap().parse().unwrap());
        let kind = c[0].split(|ch: char| ch.is_ascii_digit() || ch == '=').next().unwrap().trim();
        *seen.entry(kind.to_string()).or_default() += 1;
    }
    for reply in [
        "OK",
        "OK v",
        "SLOT",
        "NO another space",
        "NO term",
        "NO ready since v",
        "NO behind v",
        "NO not ready since v",
        "NO not learned yet",
        "NO ambiguous identity",
        "NO bad request",
        "NO group",
    ] {
        assert!(seen.get(reply).is_some_and(|n| *n >= 5), "{reply} not exercised: {seen:?}");
    }
}

/// No term is decided past the highest, 2^64 - 2 (AFR-R-60, ST-2), and no standby is promoted whose answer
/// says both that it is proven and that it is not. C++ takes the last of the two (rust/README.md).
#[test]
#[ignore]
fn promotion_refuses_the_highest_term_and_a_contradiction() {
    let cases = [
        (u64::MAX - 2, "proven=1", true),
        (u64::MAX - 1, "proven=1", false),
        (u64::MAX, "proven=1", false),
        (4, "proven=1 proven=0", false),
        (4, "proven=0 proven=1", false),
    ];
    let runs = cases.iter().flat_map(|c| [(c, RUST.to_string()), (c, cxx())]);
    for (&(term, proven, promoted), binary) in runs {
        let promoted = promoted || (binary != RUST && proven == "proven=0 proven=1");
        let (silent, standby) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
        let [p, s] = [&silent, &standby].map(|l| l.local_addr().unwrap().to_string());
        let asked = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&asked);
        thread::spawn(move || {
            for mut c in standby.incoming().map(|c| c.unwrap().into()) {
                let _ = read_line(&mut c, TIMEOUT);
                let _ = write_line(&mut c, format!("role=s uuid=aa term={term} {proven}").as_bytes());
                count.fetch_add(1, SeqCst);
            }
        });
        let dir = TestDir::new("wit-t");
        let pair = format!("0={p},{s}");
        let flags = ["--group", &pair, "--failover-ms", "100", "--poll-ms", "20"];
        let w = group_with(&dir, &[binary], &flags).remove(0);
        w.ask(format!("COMMIT ha/0 7 aa {term} 0 0").as_bytes()).unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while asked.load(SeqCst) < 5 {
            assert!(Instant::now() < end, "the standby is not asked");
            thread::sleep(Duration::from_millis(10));
        }
        let expect = if promoted { format!("STATE 8 aa {} 1 1", term + 1) } else { format!("STATE 7 aa {term} 0 0") };
        assert_eq!(String::from_utf8(w.ask(b"READ ha/0").unwrap()).unwrap(), expect);
    }
}

/// Both stop before listening, with the same text and exit status. The usage text and TLS differ (rust/README.md).
#[test]
#[ignore]
fn the_same_starts_are_refused() {
    let dir = TestDir::new("wit-args");
    std::fs::create_dir_all(dir.path().join("directory")).unwrap();
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let (peer, other) = (format!("127.0.0.1:{port}"), port ^ 1);
    let long = format!("{}@{peer}", "n".repeat(64));
    let files = [
        ("damaged", "what is this\n"),
        ("both", "open 5\npromised ha/0 0\n"),
        ("open-only", "open ha/0 5\n"),
        ("extra-open", "open ha/0 4 5\n"),
        ("extra-promised", "promised ha/0 4 5\n"),
        ("long-promised", "promised ha/0 000000000000000000005\n"),
        ("long-chosen", "chosen ha/0 000000000000000000005 a\n"),
        ("long-accepted", "accepted ha/0 5 000000000000000000005 a\n"),
        ("glued", "chosen ha/0 7x\n"),
        ("negative", "promised ha/0 -1\n"),
        ("unknown", "frobnicate ha/0 1\n"),
        ("good", "chosen ha/0 3 aa 1 0 0\nopen ha/0 4\npromised ha/0 0\naccepted ha/0 0 0 -\n"),
        ("empty", ""),
    ];
    for (name, text) in files {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let lines = [
        "--port".to_string(),
        "--nonsense 1".into(),
        "--new-state 2".into(),
        "--health-verb maybe".into(),
        "--peers ''".into(),
        "--primary 127.0.0.1".into(),
        "--standby :5".into(),
        "--group 0=127.0.0.1:5".into(),
        "--group x".into(),
        "--host localhost".into(),
        "--host 192.0.2.1".into(),
        "--host 127.0.0.2".into(),
        "--host 0.0.0.0".into(),
        "--debug-clock-offset-ms 5".into(),
        "--group 3=192.0.2.1:5,127.0.0.1:6".into(),
        format!("--peers {peer},"),
        format!("--peers {peer},nohost"),
        format!("--peers {peer},127.0.0.1:0"),
        format!("--peers {long}"),
        format!("--peers a@{peer},a@127.0.0.1:{other}"),
        format!("--peers {peer} --id 1"),
        format!("--peers 127.0.0.1:{other}"),
        format!("--peers {peer},no-such-host.invalid:{other}"),
        format!("--peers {peer},{peer}"),
        format!("--peers {peer},127.0.0.2:{port}"),
        format!("--peers {peer},192.0.2.1:5,192.0.2.1:5"),
        format!("--peers 192.0.2.1:{port}"),
        format!("--peers {peer},192.0.2.1:5"),
        format!("--peers 127.0.0.2:{port}"),
        "--state DIR/absent".into(),
        "--state DIR/directory".into(),
        "--state DIR/good/below".into(),
        "--state DIR/good --new-state 1".into(),
        "--state DIR/absent/below --new-state 1".into(),
        "--state DIR/damaged".into(),
        "--state DIR/both".into(),
        "--state DIR/open-only".into(),
        "--state DIR/extra-open".into(),
        "--state DIR/extra-promised".into(),
        "--state DIR/long-promised".into(),
        "--state DIR/long-chosen".into(),
        "--state DIR/long-accepted".into(),
        "--state DIR/glued".into(),
        "--state DIR/negative".into(),
        "--state DIR/unknown".into(),
        "--state DIR/empty".into(),
        "--state /proc/self/mem".into(),
        "--state /proc/sys/vm/compact_memory".into(), // nobody may read it
        "--state DIR/good".into(),
    ];
    let mut wrong = Vec::new();
    for line in &lines {
        let [c, r] = [cxx(), RUST.to_string()].map(|binary| {
            let line = line.replace("DIR", dir.path().to_str().unwrap());
            let mut args = vec!["--port".to_string(), port.to_string()];
            if !line.contains("--state") {
                args.extend(["--state".into(), dir.path().join("good").to_str().unwrap().into()]);
            }
            args.extend(line.split(' ').map(|a| a.replace("''", "")));
            let mut child =
                Command::new(binary).args(&args).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
            let pid = child.id();
            let end = Instant::now() + Duration::from_secs(10);
            while child.try_wait().unwrap().is_none() {
                if Instant::now() > end {
                    child.kill().unwrap();
                }
                thread::sleep(Duration::from_millis(2));
            }
            let out = child.wait_with_output().unwrap();
            (out.status.code(), String::from_utf8(out.stderr).unwrap().replace(&format!(".new.{pid}"), ".new.PID"))
        });
        println!("{line}: {:?} {}", c.0, c.1);
        if c != r || c.0.is_none() || c.0 == Some(0) {
            wrong.push(format!("{line}\n  C++  {c:?}\n  Rust {r:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A save that fails at any step ends the witness before its reply, with the same words and exit status.
#[test]
#[ignore]
fn a_failed_save_stops_alike() {
    for step in ["tmp-open", "tmp-write", "tmp-fsync", "rename", "dir-open", "dir-fsync"] {
        let [c, r] = [cxx(), RUST.to_string()].map(|binary| {
            let dir = TestDir::new("wit-fail");
            let mut w = group(&dir, &[binary]).remove(0);
            w.kill();
            w.child = Some(Command::new(&w.binary).args(&w.args).stderr(Stdio::piped()).spawn().unwrap());
            let end = Instant::now() + Duration::from_secs(10);
            while w.ask(b"READ up").is_none() {
                assert!(Instant::now() < end, "{} did not start", w.binary);
                thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(w.ask(format!("DEBUG FAIL-PERSIST {step} 1").as_bytes()).unwrap(), b"OK");
            assert_eq!(w.ask(b"COMMIT debug/a 1 a").unwrap(), b"OK");
            assert_eq!(w.ask(b"COMMIT debug/a 2 b").filter(|r| !r.is_empty()), None);
            let out = w.child.take().unwrap().wait_with_output().unwrap();
            let said = String::from_utf8(out.stderr).unwrap().replace(dir.path().to_str().unwrap(), "DIR");
            (out.status.code(), said)
        });
        println!("{step}: {:?} {}", c.0, c.1);
        assert_eq!(c, r, "{step}");
        assert!(c.0 == Some(3) && c.1.contains("Input/output error; stopping before any reply"), "{c:?}");
    }
}

/// Each fsync of a first start and of a save is made, and an error of it, of closing the file or of the link
/// ends the witness with the same words.
#[test]
#[ignore]
fn a_failed_call_of_a_save_stops_alike() {
    let lib = TestDir::new("wit-lib");
    std::fs::create_dir_all(lib.path()).unwrap();
    let so = lib.path().join("fail_saves.so");
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fail_saves.c");
    assert!(Command::new("cc").args(["-shared", "-fPIC", "-o"]).arg(&so).arg(source).status().unwrap().success());
    let appeared = "create DIR//w0 (it appeared after this witness looked: refusing to replace it): File exists";
    for (fail, said) in [
        ("fsync:1", "fsync DIR//w0.new.PID: Input/output error"),
        ("fsync:2", "fsync directory DIR/: Input/output error"),
        ("fsync:3", "fsync DIR//w0.tmp: Input/output error"),
        ("fsync:4", "fsync directory DIR/: Input/output error"),
        ("close:1", "close DIR//w0.new.PID: Input/output error"),
        ("close:3", "close DIR//w0.tmp: Input/output error"),
        ("link:1", "link to DIR//w0: Operation not permitted"),
        ("link:17", appeared),
    ] {
        let [c, r] = [cxx(), RUST.to_string()].map(|binary| {
            let dir = TestDir::new("wit-calls");
            let mut w = group(&dir, &[binary]).remove(0);
            w.kill();
            std::fs::remove_file(&w.state).unwrap();
            let state = format!("{}//w0", dir.path().display()); // named as given, not tidied
            let args = w.args.iter().map(|a| if *a == w.state.display().to_string() { &state } else { a });
            let mut start = Command::new(&w.binary);
            start.args(args).args(["--new-state", "1"]).env("LD_PRELOAD", &so).env("FAIL", fail);
            w.child = Some(start.stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap());
            let pid = w.child.as_ref().unwrap().id();
            let end = Instant::now() + Duration::from_secs(10);
            while w.child.as_mut().unwrap().try_wait().unwrap().is_none() {
                assert!(Instant::now() < end, "{} goes on after {fail}", w.binary);
                assert_eq!(w.ask(b"COMMIT debug/a 1 a").filter(|r| !r.is_empty()), None, "{fail}");
                thread::sleep(Duration::from_millis(5));
            }
            let out = w.child.take().unwrap().wait_with_output().unwrap();
            let plain =
                |s: String| s.replace(dir.path().to_str().unwrap(), "DIR").replace(&format!(".new.{pid}"), ".new.PID");
            let files = std::fs::read_dir(dir.path()).unwrap();
            let left: BTreeSet<_> = files.map(|f| plain(f.unwrap().file_name().into_string().unwrap())).collect();
            (out.status.code(), plain(String::from_utf8(out.stderr).unwrap()), left)
        });
        assert_eq!(c, r, "{fail}");
        let said = format!("paxos: cannot save state: {said}; stopping before any reply that depends on it\n");
        assert_eq!((c.0, c.1), (Some(3), said), "{fail}");
    }
}

/// Every request that needs the others is refused alike by one witness of three.
#[test]
#[ignore]
fn no_quorum_is_answered_alike() {
    thread::scope(|s| {
        for binary in [cxx(), RUST.to_string()] {
            s.spawn(move || {
                let dir = TestDir::new("wit-alone");
                let flags = ["--group", "0=127.0.0.1:1,127.0.0.1:2"];
                let mut w = group_with(&dir, &[binary.clone(), binary.clone(), binary], &flags);
                w.truncate(1);
                for line in [
                    "PLACEMENT GET",
                    "PLACEMENT SYNC",
                    "PLACEMENT INIT a",
                    "PLACEMENT CAS 1 a",
                    "LEASES TAKE 1",
                    "LEASES ID",
                    "NOTREADY aa 0 after=1",
                    "READY aa 0 after=1",
                    "SLOT aa 127.0.0.1:1",
                ] {
                    let reply = String::from_utf8(w[0].ask(line.as_bytes()).unwrap()).unwrap();
                    assert_eq!(reply, "NO no quorum", "{}: {line}", w[0].binary);
                }
            });
        }
    });
}

/// The placement map's requests, and those no other test here sends.
#[test]
#[ignore]
fn placement_requests_answer_alike() {
    let (dc, dr) = (TestDir::new("wit-plc"), TestDir::new("wit-plr"));
    let flags = ["--debug", "1"];
    let both = [(&dc, cxx()), (&dr, RUST.to_string())].map(|(d, b)| group_with(d, &[b], &flags).remove(0));
    let expected = [
        ("PLACEMENT GET", "NONE"),
        ("PLACEMENT SYNC", "STATE 0 -"),
        ("PLACEMENT CAS 0 a", "NO bad request"),
        ("PLACEMENT CAS 1 a", "NO version 0"),
        ("PLACEMENT INIT", "NO bad request"),
        ("PLACEMENT INIT a b", "OK"),
        ("PLACEMENT INIT a b", "OK"),
        ("PLACEMENT INIT c", "NO already initialised"),
        ("PLACEMENT GET", "MAP a b"),
        ("PLACEMENT CAS 1", "NO bad request"),
        ("PLACEMENT CAS 000000000000000000001 c", "OK"),
        ("PLACEMENT CAS 1 d", "NO version 2"),
        ("PLACEMENT SYNC MOVE", "STATE 2 c"),
        ("PLACEMENT", "NO bad request"),
        ("PLACEMENT PUT x", "NO bad request"),
        ("HEALTH", "OK cert_days=-1"),
        ("STATUS", "NO unknown request"),
        ("KEEP 1", "NO unknown request"),
        ("", "NO unknown request"),
        ("DEBUG CLOCK-OFFSET-MS -5", "OK"),
        ("DEBUG CLOCK-OFFSET-MS", "NO bad request"),
        ("DEBUG STALL-PROMISE 5 1", "OK"),
        ("DEBUG NONSENSE", "NO bad request"),
        ("DEBUG", "NO bad request"),
        ("DEBUG STALL-PROMISE", "NO bad request"),
        ("DEBUG STALL-PROMISE 5", "NO bad request"),
        ("DEBUG STALL-PROMISE 0 0", "OK"),
        ("DEBUG PROMOTE-GATE", "NO bad request"),
        ("DEBUG PROMOTE-GATE 1", "OK"),
        ("DEBUG PROMOTE-GATE 0", "OK"),
        ("DEBUG HOLD", "OK"),
        ("DEBUG HELD", "HELD 0 0"),
        ("DEBUG RELEASE", "OK released 0"),
        ("DEBUG SKIP-COMMIT 0", "OK"),
        ("DEBUG SET-COUNTER", "NO bad request"),
        ("DEBUG SET-COUNTER 5", "OK"),
        ("DEBUG FAIL-PERSIST", "NO bad request"),
        ("DEBUG FAIL-PERSIST nonsense", "NO bad request"),
        ("DEBUG PROPOSE", "NO bad request"),
        ("DEBUG PROPOSE debug/a", "NO bad request"),
        ("DEBUG PROPOSE placement a", "NO bad request"),
        ("LEASES", "NO bad request"),
        ("LEASES TAKE", "NO bad request"),
        ("LEASES TAKE 0", "NO bad request"),
        ("LEASES TAKE 4294967297", "NO bad request"),
        ("LEASES PUT", "NO bad request"),
        ("READY", "NO bad request"),
        ("SLOT", "NO bad request"),
        ("SLOT aa", "NO bad request"),
        ("SLOT aa nohost", "NO bad request"),
        ("READ", "NO bad request"),
        ("COMMIT debug/a", "NO bad request"),
        ("PREPARE debug/a 2 5 0 -", "NO bad request"),
        ("ACCEPT debug/a 1 5 2 a", "NO bad request"),
    ];
    let got = expected.map(|(line, _)| {
        let [c, r] = both.each_ref().map(|w| String::from_utf8(w.ask(line.as_bytes()).unwrap()).unwrap());
        assert_eq!(c, r, "{line}");
        (line, c)
    });
    assert_eq!(got.each_ref().map(|(l, c)| (*l, c.as_str())), expected);
    for w in &both {
        let mut silent = TcpStream::connect(w.at).unwrap().into();
        assert_eq!(read_line(&mut silent, TIMEOUT).unwrap(), b"NO bad request", "a request that never comes");
    }
}

/// A change built on a value that another of its own proposals is about to replace would be refused.
#[test]
fn a_witness_makes_one_proposal_at_a_time() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let SocketAddr::V4(at) = port.local_addr().unwrap() else { panic!() };
    let dir = TestDir::new("wit-one");
    std::fs::create_dir_all(dir.path()).unwrap();
    std::fs::write(dir.path().join("state"), "").unwrap();
    let node = Arc::new(Node::open(dir.path().join("state"), vec![at], 0, "ha/0").unwrap());
    let acceptor = Arc::clone(&node);
    thread::spawn(move || {
        for mut c in port.incoming().map(|c| c.unwrap().into()) {
            let text = read_line(&mut c, TIMEOUT).unwrap();
            let mut line = Line(&text);
            let verb = line.word().unwrap();
            write_line(&mut c, &acceptor.handle(verb, line).unwrap()).unwrap();
        }
    });
    let inside = AtomicU64::new(0);
    thread::scope(|s| {
        for n in 0..4 {
            let (node, inside) = (&node, &inside);
            s.spawn(move || {
                for i in 0..5 {
                    let version = node.propose(
                        format!("debug/{}", i % 2).as_bytes(),
                        |_| {
                            assert_eq!(inside.fetch_add(1, SeqCst), 0, "two proposals at once");
                            thread::sleep(Duration::from_millis(10));
                            inside.fetch_sub(1, SeqCst);
                            Ok(format!("{n}.{i}").into_bytes())
                        },
                        true,
                    );
                    version.unwrap();
                }
            });
        }
    });
    assert_eq!([0, 1].map(|m| node.chosen(format!("debug/{m}").as_bytes()).version), [12, 8]);
}
