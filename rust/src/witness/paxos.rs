//! Named versioned values ("machines") kept by 3 or 5 witnesses, one single-decree Paxos instance per
//! version (docs/PAXOS_BALLOTS.md). The messages and the state file are those of tools/paxos.h.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::SocketAddrV4;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::kept::Kept;
use super::net::ask;
use super::{Line, complain, random_u64};
use crate::sys;
use crate::trace::Caller;
use crate::wal::strerror;

const ROUND: Duration = Duration::from_millis(300);
const DEADLINE: Duration = Duration::from_secs(3);

/// A chosen or accepted value. Version 0 is the empty value every machine starts from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Value {
    pub version: u64,
    pub body: Vec<u8>,
}

impl Value {
    /// "VERSION BODY", the body running to the end of the line and "-" when empty.
    pub fn parse(mut line: Line) -> Option<Value> {
        let version = line.number()?;
        let body = line.body();
        Some(Value { version, body: if body == b"-" { Vec::new() } else { body.to_vec() } })
    }

    pub fn text(&self) -> Vec<u8> {
        let body: &[u8] = if self.body.is_empty() { b"-" } else { &self.body };
        [self.version.to_string().as_bytes(), b" ", body].concat()
    }
}

/// One machine's acceptor state. `promised`, `ballot` and `accepted` belong to instance `open`; every
/// instance before it is decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acceptor {
    pub chosen: Value,
    pub open: u64,
    pub promised: u64,
    /// 0: nothing is accepted.
    pub ballot: u64,
    pub accepted: Value,
}

impl Default for Acceptor {
    fn default() -> Self {
        Acceptor { chosen: Value::default(), open: 1, promised: 0, ballot: 0, accepted: Value::default() }
    }
}

impl Acceptor {
    fn open(&mut self, version: u64) {
        if version > self.open {
            let chosen = std::mem::take(&mut self.chosen);
            *self = Acceptor { chosen, open: version, ..Acceptor::default() };
        }
    }

    fn learn(&mut self, v: &Value) {
        self.chosen = v.clone();
        self.open(v.version.saturating_add(1));
    }
}

/// The step at which a save fails, for tests (`DEBUG FAIL-PERSIST`).
pub const SAVE_STEPS: [&str; 6] = ["tmp-open", "tmp-write", "tmp-fsync", "rename", "dir-open", "dir-fsync"];

/// The acceptor's state and its file. Every reply that depends on the state follows a save of it, and a
/// save that fails ends the process, so no such reply escapes.
struct Store {
    path: PathBuf,
    machines: BTreeMap<Vec<u8>, Acceptor>,
    counter: u64,
    fail: Option<(usize, u32)>,
}

impl Store {
    fn read(path: PathBuf, legacy: &str) -> Result<Store, String> {
        let mut f = File::open(&path).map_err(|e| format!("cannot open: {}", strerror(&e)))?;
        let mut text = Vec::new();
        f.read_to_end(&mut text).map_err(|_| "read error")?;
        let machines = Store::decode(&text, legacy.as_bytes())?;
        Ok(Store { path, machines, counter: 0, fail: None })
    }

    fn chosen(&self, machine: &[u8]) -> Value {
        self.machines.get(machine).map(|a| a.chosen.clone()).unwrap_or_default()
    }

    fn learn(&mut self, machine: &[u8], v: &Value) {
        if v.version > self.chosen(machine).version {
            self.machines.entry(machine.to_vec()).or_default().learn(v);
            self.save();
        }
    }

    fn save(&mut self) {
        let failing = match &mut self.fail {
            Some((_, skip)) if *skip > 0 => {
                *skip -= 1;
                None
            }
            Some((step, _)) => Some(*step),
            None => None,
        };
        let mut tmp = self.path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let hit = |step| if failing == Some(step) { Err(io::Error::from_raw_os_error(5)) } else { Ok(()) };
        let write = || {
            let mut open = OpenOptions::new();
            open.write(true).create(true).truncate(true).mode(0o644);
            let mut f = step("open", &tmp, hit(0).and_then(|()| open.open(&tmp)))?;
            step("write", &tmp, f.write_all(&self.encode()).and(hit(1)))?;
            step("fsync", &tmp, f.sync_all().and(hit(2)))?;
            step("close", &tmp, sys::close(f))?;
            step("rename to", &self.path, hit(3).and_then(|()| fs::rename(&tmp, &self.path)))?;
            sync_dir(&self.path, hit)
        };
        write().unwrap_or_else(|failed| cannot_save(failed));
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (m, a) in &self.machines {
            for (key, value) in [
                ("chosen", a.chosen.text()),
                ("open", a.open.to_string().into_bytes()),
                ("promised", a.promised.to_string().into_bytes()),
                ("accepted", [a.ballot.to_string().as_bytes(), b" ", &a.accepted.text()].concat()),
            ] {
                out.extend([key.as_bytes(), b" ", m, b" ", &value, b"\n"].concat());
            }
        }
        out
    }

    /// A witness must never run on part of its promises: any line it cannot read is an error. Files from
    /// before machines had names ("open V": two fields) hold one machine, `legacy`.
    fn decode(text: &[u8], legacy: &[u8]) -> Result<BTreeMap<Vec<u8>, Acceptor>, String> {
        let lines = || text.split(|b| *b == b'\n').filter(|l| !l.is_empty());
        let (mut unnamed, mut named) = (false, false);
        for line in lines() {
            let mut l = Line(line);
            if matches!(l.word(), Some(b"open" | b"promised")) {
                l.word();
                if l.word().is_none() { unnamed = true } else { named = true }
            }
        }
        if unnamed && named {
            return Err("both unnamed and named machine lines".into());
        }
        let mut machines = BTreeMap::<Vec<u8>, Acceptor>::new();
        for line in lines() {
            let mut l = Line(line);
            let read = (|| {
                let key = l.word()?;
                let machine = if unnamed { legacy } else { l.word()? };
                // As in C++: a longer number is damage, zeros in front or not.
                let mut numbers = Line(l.0);
                if (0..if key == b"accepted" { 2 } else { 1 }).any(|_| numbers.word().is_none_or(|n| n.len() > 20)) {
                    return None;
                }
                let a = machines.entry(machine.to_vec()).or_default();
                match key {
                    b"chosen" => a.chosen = Value::parse(l)?,
                    b"accepted" => {
                        a.ballot = l.number()?;
                        a.accepted = Value::parse(l)?;
                    }
                    b"open" | b"promised" => {
                        *(if key == b"open" { &mut a.open } else { &mut a.promised }) = l.number()?;
                        if l.word().is_some() {
                            return None;
                        }
                    }
                    _ => return None,
                }
                Some(())
            })();
            read.ok_or_else(|| format!("cannot read line: {}", String::from_utf8_lossy(line)))?;
        }
        Ok(machines)
    }
}

/// What a save was doing when it failed, in C++'s words.
type Failed = (String, io::Error);

fn step<T>(what: &str, path: &Path, r: io::Result<T>) -> Result<T, Failed> {
    r.map_err(|e| (format!("{what} {}", path.display()), e))
}

fn sync_dir(path: &Path, hit: impl Fn(usize) -> io::Result<()>) -> Result<(), Failed> {
    let at = path.as_os_str().as_bytes();
    let dir = match at.iter().rposition(|b| *b == b'/') {
        None => Path::new("."),
        Some(0) => Path::new("/"),
        Some(slash) => Path::new(OsStr::from_bytes(&at[..slash])),
    };
    let d = step("open directory", dir, hit(4).and_then(|()| File::open(dir)))?;
    step("fsync directory", dir, d.sync_all().and(hit(5)))
}

fn cannot_save((what, e): Failed) -> ! {
    complain(format_args!(
        "paxos: cannot save state: {what}: {}; stopping before any reply that depends on it",
        strerror(&e)
    ));
    sys::exit_now(3)
}

/// Creates a state file durably. It is linked into place, so a file that appeared meanwhile
/// (another start of the same witness) ends this start instead of being replaced.
pub fn create_state(path: &Path, bytes: &[u8]) {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".new.{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let make = || {
        let mut f = step("open", &tmp, OpenOptions::new().write(true).create_new(true).mode(0o644).open(&tmp))?;
        step("write", &tmp, f.write_all(bytes))?;
        step("fsync", &tmp, f.sync_all())?;
        step("close", &tmp, sys::close(f))?;
        let linked = fs::hard_link(&tmp, path).map_err(|e| {
            let at = path.display();
            let what = if e.kind() == io::ErrorKind::AlreadyExists {
                format!("create {at} (it appeared after this witness looked: refusing to replace it)")
            } else {
                format!("link to {at}")
            };
            (what, e)
        });
        let _ = fs::remove_file(&tmp);
        linked?;
        sync_dir(path, |_| Ok(()))
    };
    make().unwrap_or_else(|failed| cannot_save(failed));
}

/// The state file of a witness that is stopped.
pub struct Offline(Store);

impl Offline {
    pub fn read(path: &Path, legacy: &str) -> Result<Offline, String> {
        Store::read(path.into(), legacy).map(Offline)
    }

    pub fn acceptor(&self, machine: &[u8]) -> Acceptor {
        self.0.machines.get(machine).cloned().unwrap_or_default()
    }

    /// A new file `to`: this one, but `chosen` is all that the machine knows (docs/AFR_AUTHORITY_REFOUND.md 4.1).
    pub fn write_reset(mut self, machine: &[u8], chosen: Value, to: &Path) {
        let mut a = Acceptor::default();
        a.learn(&chosen);
        self.0.machines.insert(machine.to_vec(), a);
        create_state(to, &self.0.encode());
    }
}

/// Test hooks (`snc_rs_witness --debug 1`).
#[derive(Default)]
pub struct Debug {
    pub skip_commits: AtomicU32,
    pub stall_ms: AtomicU64,
    pub stalls: AtomicU32,
    pub clock_offset_ms: AtomicI64,
    /// Every ballot this process takes, while recording.
    pub ballots: Mutex<Option<Vec<u64>>>,
}

fn take_one(n: &AtomicU32) -> bool {
    let left = n.load(Relaxed);
    left > 0 && n.compare_exchange(left, left - 1, Relaxed, Relaxed).is_ok()
}

pub struct Node {
    peers: Vec<Kept>,
    id: usize,
    store: Mutex<Store>,
    /// This process's own proposals do not race each other.
    proposing: Mutex<()>,
    pub debug: Debug,
}

impl Node {
    /// This process is `peers[id]`; `path` must exist.
    pub fn open(path: PathBuf, peers: Vec<SocketAddrV4>, id: usize, legacy: &str) -> Result<Node, String> {
        let store = Mutex::new(Store::read(path, legacy)?);
        let peers = peers.into_iter().map(Kept::new).collect();
        Ok(Node { peers, id, store, proposing: Mutex::new(()), debug: Debug::default() })
    }

    /// This witness's latest chosen value, which may be behind.
    pub fn chosen(&self, machine: &[u8]) -> Value {
        self.store().chosen(machine)
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap()
    }

    fn is_majority(&self, n: usize) -> bool {
        n > self.peers.len() / 2
    }

    pub fn fail_save(&self, step: usize, skip: u32) {
        self.store().fail = Some((step, skip));
    }

    pub fn set_counter(&self, c: u64) {
        self.store().counter = c;
    }

    /// The acceptor's side of a request; None when the verb is not Paxos.
    pub fn handle(&self, verb: &[u8], mut line: Line) -> Option<Vec<u8>> {
        if !matches!(verb, b"READ" | b"PREPARE" | b"ACCEPT" | b"COMMIT") {
            return None;
        }
        let bad = Some(b"NO bad request".to_vec());
        let Some(machine) = line.word() else { return bad };
        let mut store = self.store();
        match verb {
            b"READ" => return Some([b"STATE ", &store.chosen(machine).text()[..]].concat()),
            b"COMMIT" => {
                let Some(v) = Value::parse(line) else { return bad };
                store.learn(machine, &v);
                return Some(b"OK".to_vec());
            }
            _ => {}
        }
        let prepare = verb == b"PREPARE";
        let (Some(version), Some(ballot)) = (line.number(), line.number()) else { return bad };
        // PREPARE carries the chosen value its proposer builds on, ACCEPT the proposed one.
        let Some(value) = Value::parse(line) else { return bad };
        if version == 0 || value.version != version - u64::from(prepare) {
            return bad;
        }
        if prepare {
            store.learn(machine, &value);
        }
        let a = store.machines.entry(machine.to_vec()).or_default();
        if version <= a.chosen.version {
            return Some([b"LATE ", &a.chosen.text()[..]].concat());
        }
        if version < a.open {
            return Some(b"NO behind".to_vec());
        }
        a.open(version);
        if ballot < a.promised || (prepare && ballot == a.promised) {
            return Some(format!("NACK {}", a.promised).into_bytes());
        }
        a.promised = ballot;
        if !prepare {
            a.ballot = ballot;
            a.accepted = value;
            store.save();
            return Some(b"ACCEPTED".to_vec());
        }
        let promise = [format!("PROMISE {} ", a.ballot).as_bytes(), &a.accepted.text()].concat();
        store.save();
        if take_one(&self.debug.stalls) {
            thread::sleep(Duration::from_millis(self.debug.stall_ms.load(Relaxed)));
        }
        Some(promise)
    }

    /// The replies that arrived; a missing one may still have taken effect.
    fn broadcast(&self, line: &[u8], kept: bool) -> Vec<Vec<u8>> {
        let caller = Caller::path();
        let one = |peer: &Kept| {
            let _caller = Caller::enter(&caller);
            if kept { peer.ask(line, ROUND) } else { ask(peer.to, line, ROUND) }.ok()
        };
        thread::scope(|s| {
            let asks: Vec<_> = self.peers.iter().map(|p| s.spawn(move || one(p))).collect();
            asks.into_iter().filter_map(|a| a.join().unwrap()).collect()
        })
    }

    /// The newest value a majority has learned. A value chosen but not yet announced is not in it.
    pub fn read_latest(&self, machine: &[u8], kept: bool) -> Option<Value> {
        let _caller = Caller::enter("read_latest");
        let learned: Vec<Value> = self
            .broadcast(&[b"READ ", machine].concat(), kept)
            .iter()
            .filter_map(|r| Value::parse(Line(r.strip_prefix(b"STATE ")?)))
            .collect();
        if !self.is_majority(learned.len()) {
            return None;
        }
        let mut store = self.store();
        store.learn(machine, &learned.into_iter().max_by_key(|v| v.version)?);
        Some(store.chosen(machine))
    }

    /// The latest value, linearizably: every value chosen before the call is this one or older. Phase 1 on
    /// the next instance finds a value chosen but announced to nobody, and phase 2 finishes it.
    /// `kept`: on connections that stay, for a slot that moves.
    pub fn read_linear(&self, machine: &[u8], kept: bool) -> Option<Value> {
        let _caller = Caller::enter("read_linear");
        let _one = self.proposing.lock().unwrap();
        let end = Instant::now() + DEADLINE;
        while Instant::now() < end {
            if let Some(base) = self.read_latest(machine, kept)
                && let Some((ballot, accepted)) = self.phase1(machine, &base, kept)
            {
                let Some(v) = accepted else { return Some(base) };
                if self.phase2(machine, ballot, &v) {
                    self.announce(machine, &v);
                    continue;
                }
            }
            back_off();
        }
        None
    }

    /// Changes a machine: `change` gets the latest value and returns the wanted body, or why it is refused.
    /// Returns the version that holds the wanted body.
    /// `fresh`: always choose a new instance, and never answer with the version of a value adopted in
    /// phase 1, which another request may already have been answered with (docs/SYNC_READINESS.md 7).
    pub fn propose(
        &self,
        machine: &[u8],
        mut change: impl FnMut(&Value) -> Result<Vec<u8>, String>,
        fresh: bool,
    ) -> Result<u64, String> {
        let _caller = Caller::enter("propose");
        let _one = self.proposing.lock().unwrap();
        let end = Instant::now() + DEADLINE;
        while Instant::now() < end {
            let Some(base) = self.read_latest(machine, false) else {
                back_off();
                continue;
            };
            let want = change(&base)?;
            if !fresh && want == base.body {
                return Ok(base.version);
            }
            let Some((ballot, accepted)) = self.phase1(machine, &base, false) else {
                back_off();
                continue;
            };
            let adopted = accepted.is_some();
            let v = accepted.unwrap_or_else(|| Value { version: base.version + 1, body: want.clone() });
            if !self.phase2(machine, ballot, &v) {
                back_off();
                continue;
            }
            if take_one(&self.debug.skip_commits) {
                self.store().learn(machine, &v);
            } else {
                self.announce(machine, &v);
            }
            if v.body == want && !(fresh && adopted) {
                return Ok(v.version);
            }
        }
        Err("no quorum".into())
    }

    /// A ballot a majority promised in the instance after `base`, with the value accepted there at the
    /// highest ballot: it may already be chosen, so it must be the one proposed.
    fn phase1(&self, machine: &[u8], base: &Value, kept: bool) -> Option<(u64, Option<Value>)> {
        let ballot = self.next_ballot();
        let head = format!(" {} {ballot} ", base.version.checked_add(1)?);
        let (mut promises, mut late, mut best) = (0, false, (0, None));
        for r in self.broadcast(&[b"PREPARE ", machine, head.as_bytes(), &base.text()].concat(), kept) {
            let mut l = Line(&r);
            match l.word() {
                Some(b"PROMISE") => {
                    let Some(b) = l.number() else { continue };
                    let Some(v) = Value::parse(l) else { continue };
                    promises += 1;
                    if b > best.0 {
                        best = (b, Some(v));
                    }
                }
                Some(b"NACK") => self.saw_ballot(l),
                Some(b"LATE") => late = true,
                _ => {}
            }
        }
        (!late && self.is_majority(promises)).then_some((ballot, best.1))
    }

    fn phase2(&self, machine: &[u8], ballot: u64, v: &Value) -> bool {
        let head = format!(" {} {ballot} ", v.version);
        let mut accepted = 0;
        for r in self.broadcast(&[b"ACCEPT ", machine, head.as_bytes(), &v.text()].concat(), false) {
            if r == b"ACCEPTED" {
                accepted += 1;
            } else if let Some(nack) = r.strip_prefix(b"NACK ") {
                self.saw_ballot(Line(nack));
            }
        }
        self.is_majority(accepted)
    }

    /// Best effort: a witness that misses it learns the value from a later proposal or read.
    fn announce(&self, machine: &[u8], v: &Value) {
        self.broadcast(&[b"COMMIT ", machine, b" ", &v.text()].concat(), false);
        self.store().learn(machine, v);
    }

    /// The wall clock keeps a restarted process above the ballots it used; the acceptors' promises, not
    /// this, make a reused ballot safe (docs/PAXOS_BALLOTS.md 4).
    pub fn next_ballot(&self) -> u64 {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let now = now.wrapping_add_signed(self.debug.clock_offset_ms.load(Relaxed));
        let mut store = self.store();
        store.counter = store.counter.wrapping_add(1).max(now);
        let ballot = store.counter << 6 | self.id as u64;
        if let Some(b) = &mut *self.debug.ballots.lock().unwrap() {
            b.push(ballot);
        }
        ballot
    }

    fn saw_ballot(&self, mut nack: Line) {
        if let Some(b) = nack.number() {
            let mut store = self.store();
            store.counter = store.counter.max(b >> 6);
        }
    }
}

fn back_off() {
    thread::sleep(Duration::from_millis(2 + random_u64() % 20));
}
