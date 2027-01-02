//! Moves of slots between three groups in every order (docs/RUST_STAGE5_DESIGN.md, section 6): two drivers that do not know
//! of each other, requests that are late or lost, nodes that adopt a map late or not at all, and crashes that take what is
//! not durable, while clients write, create, delete and repeat.

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use common::{Rng, seed};
use snc_core::account::*;
use snc_core::cluster::{Arrival, Home, Map, parse};
use snc_core::testdir::{TestDir, free_ports, leases};
use snc_core::{
    Chain, Config, ExecOptions, Image, Limits, ObjectId, Pending, Seq, Shard, Status, Step, Team, adopt_map,
};

const SLOTS: [u16; 2] = [7, 4000];

#[derive(Clone, Copy, PartialEq, Debug)]
enum At {
    Prepared,
    Sealed,
    Staged,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Move {
    by: u64,
    slot: u16,
    from: u16,
    to: u16,
    epoch: u64,
    at: At,
}

/// What is asked of a node, on its way there. Those that the node checks against the placement are checked first and done
/// at any time after.
enum Ask {
    Seal(Move),
    Unseal { slot: u16, by: u64 },
    Stage(Move, Option<(u64, u64)>, Vec<Image>),
}

/// What a node does for a request.
enum Doing {
    Seal(Move),
    Unseal {
        slot: u16,
        by: u64,
    },
    Stage(Move, Box<Chain>),
    /// It is in the log, up to there.
    Written(Option<Move>, u64),
}

struct Node {
    dir: TestDir,
    shard: Option<Shard>,
    /// And from which step on.
    doing: Vec<(u64, Doing)>,
    asked: Vec<Asked>,
}

/// A client's request without an answer yet.
struct Asked {
    id: ObjectId,
    what: What,
    p: Pending,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Deposit,
    Delete,
}

/// What clients know of an object.
#[derive(Default, Debug)]
struct Known {
    /// Deposits that were answered, and those that may have happened.
    done: i64,
    tried: i64,
    deleting: bool,
    deleted: bool,
}

/// One client sends the same numbered deposit until it is answered, and as a new one only after "moved".
struct Repeats {
    id: ObjectId,
    session: Seq,
    node: usize,
}

struct World {
    v2: bool,
    maps: Vec<Arc<Map>>,
    under_way: Option<Move>,
    moves: u64,
    steps: u64,
    nodes: Vec<Node>,
    asks: Vec<(usize, Ask)>,
    known: BTreeMap<ObjectId, Known>,
    repeats: Option<Repeats>,
    seen: BTreeMap<&'static str, u64>,
}

fn limits(rng: &mut Rng) -> Limits {
    let time = if rng.chance(90) { Duration::ZERO } else { Duration::MAX };
    Limits { time, bytes: if rng.chance(50) { 1 } else { u64::MAX }, window: u64::MAX }
}

impl World {
    fn new(v2: bool) -> World {
        let groups = (0..3).map(|_| format!("127.0.0.1:{}:1", free_ports(1))).collect::<Vec<_>>().join(",");
        let map = Arc::new(Map { epoch: 1, ..Map::new(parse(&groups).unwrap()).unwrap() });
        let node = |_| Node { dir: TestDir::new("moves"), shard: None, doing: Vec::new(), asked: Vec::new() };
        let mut w = World {
            v2,
            maps: vec![map],
            under_way: None,
            moves: 0,
            steps: 0,
            nodes: (0..3).map(node).collect(),
            asks: Vec::new(),
            known: BTreeMap::new(),
            repeats: None,
            seen: BTreeMap::new(),
        };
        (0..3).for_each(|n| w.start(n, 0));
        for slot in SLOTS {
            let g = w.owner(slot);
            for _ in 0..4 {
                let s = w.nodes[g].shard.as_mut().unwrap();
                let id = s.mint(|_, at| at == slot).unwrap();
                let p = s.create_as(id, TYPE_ID, &create_args(0, 1, b"a", b"b"));
                assert_eq!(s.wait(p).status, Status::Ok);
                w.known.insert(id, Known::default());
            }
        }
        w
    }

    fn saw(&mut self, what: &'static str) {
        *self.seen.entry(what).or_default() += 1;
    }

    fn now(&self) -> &Arc<Map> {
        self.maps.last().unwrap()
    }

    fn owner(&self, slot: u16) -> usize {
        self.now().group_of[usize::from(slot)].into()
    }

    fn start(&mut self, n: usize, map: usize) {
        let cluster = Some(Home::new(self.maps[map].clone(), n as u16, 0));
        let cfg = Config { segment_bytes: 5 << 20, cluster, ..Config::default() };
        let of = Shard::start(self.nodes[n].dir.path(), &leases(), &cfg, 1, |_| {}, |_| Box::new(|| {}));
        self.nodes[n].shard = Some(of.unwrap().1.remove(0));
    }

    fn crash(&mut self, n: usize, rng: &mut Rng) {
        let had = self.epoch(n);
        let node = &mut self.nodes[n];
        (node.shard, node.doing) = (None, Vec::new());
        node.asked.clear();
        let least = had as usize - 1;
        let map = if rng.chance(50) { least } else { self.maps.len() - 1 };
        self.start(n, map);
    }

    fn shard(&mut self, n: usize) -> &mut Shard {
        self.nodes[n].shard.as_mut().unwrap()
    }

    fn epoch(&self, n: usize) -> u64 {
        self.nodes[n].shard.as_ref().unwrap().home().unwrap().map.epoch
    }

    fn adopt(&mut self, n: usize, map: usize) {
        let map = self.maps[map].clone();
        if map.epoch > self.epoch(n) {
            self.shard(n).set_map(map);
            self.shard(n).map_changed();
        }
    }

    fn prepare(&mut self, slot: u16, to: u16) {
        let from = self.owner(slot) as u16;
        if self.under_way.is_none() && from != to {
            self.moves += 1;
            let epoch = self.now().epoch + 1;
            self.under_way = Some(Move { by: self.moves, slot, from, to, epoch, at: At::Prepared });
        }
    }

    /// Only the placement says it: whoever acts on an older one is told so there.
    fn goes_on(&mut self, m: Move, at: At) {
        if let Some(now) = self.under_way.as_mut().filter(|now| **now == m) {
            now.at = at;
        }
    }

    fn commit(&mut self, m: Move) {
        if self.under_way.take_if(|now| *now == m).is_none() {
            return;
        }
        let mut map = Map::clone(self.now());
        (map.epoch, map.group_of[usize::from(m.slot)]) = (m.epoch, m.to as u8);
        if self.v2 {
            map.arrived[usize::from(m.slot)] = Arrival { by: m.by, epoch: m.epoch };
        }
        self.maps.push(Arc::new(map));
        self.saw("committed");
    }

    /// A driver looks where the move is and does the next thing, whatever else was done since.
    fn drive(&mut self, rng: &mut Rng) {
        let Some(m) = self.under_way else {
            let slot = SLOTS[rng.below(2) as usize];
            if rng.chance(60) {
                self.prepare(slot, rng.below(3) as u16);
            } else {
                let n = self.owner(slot);
                let st = self.shard(n).report_state(slot).state;
                self.asks.push((n, Ask::Unseal { slot, by: st.by }));
            }
            return;
        };
        let (from, to) = (usize::from(m.from), usize::from(m.to));
        match m.at {
            _ if rng.chance(if m.at == At::Prepared { 1 } else { 6 }) => {
                self.under_way = None;
                self.saw("given up");
            }
            At::Prepared if rng.chance(50) => self.asks.push((from, Ask::Seal(m))),
            At::Prepared | At::Sealed => {
                let have = self.shard(to).images(m.slot);
                let (s, mut last) = (self.shard(from), m.at == At::Sealed);
                // Who asks for the last copy before it may have it gets it only once the seal stays.
                if !last && s.export(m.slot, m.by, true, &have).is_ok() {
                    assert_eq!(s.settled_at(s.sealed_at(m.slot, m.by)), Ok(true));
                    last = true;
                }
                match s.export(m.slot, m.by, last, &have) {
                    Ok((images, sum)) => self.asks.push((to, Ask::Stage(m, last.then_some(sum), images))),
                    Err(why) => assert!(!last, "{m:?}: {why:?}"),
                }
            }
            At::Staged => self.commit(m),
        }
    }

    /// A request arrives, or never does.
    fn take_in(&mut self, rng: &mut Rng) {
        if self.asks.is_empty() {
            return;
        }
        let at = rng.below(self.asks.len() as u64) as usize;
        let (n, ask) = self.asks.swap_remove(at);
        if rng.chance(10) {
            return;
        }
        let doing = match ask {
            Ask::Seal(m) if self.under_way == Some(m) => Doing::Seal(m),
            Ask::Stage(m, last, images) if self.under_way == Some(m) => {
                let c = Chain::new((m.slot, m.by, m.from, m.epoch), last, images);
                Doing::Stage(m, c.into())
            }
            Ask::Unseal { slot, by } if self.owner(slot) == n && self.under_way.is_none_or(|m| m.by != by) => {
                Doing::Unseal { slot, by }
            }
            _ => return self.saw("late"),
        };
        // Some stand still for long.
        let from = self.steps + if rng.chance(15) { rng.below(600) } else { 0 };
        self.nodes[n].doing.push((from, doing));
    }

    fn work(&mut self, n: usize, rng: &mut Rng) {
        let now = self.steps;
        let able = |n: usize| (0..self.nodes[n].doing.len()).filter(|&i| self.nodes[n].doing[i].0 <= now).collect();
        let all = (n..n + 3).map(|n| (n % 3, able(n % 3))).find(|(_, able): &(_, Vec<_>)| !able.is_empty());
        let Some((n, able)) = all else { return };
        let at = able[rng.below(able.len() as u64) as usize];
        let (_, doing) = self.nodes[n].doing.swap_remove(at);
        let s = self.shard(n);
        let next = match doing {
            Doing::Seal(m) => s.seal(m.slot, m.by, m.to, m.epoch).ok().map(|lsn| Doing::Written(Some(m), lsn)),
            Doing::Unseal { slot, by } => s.unseal(slot, by).ok().map(|lsn| Doing::Written(None, lsn)),
            Doing::Stage(_, mut c) if rng.chance(2) => {
                s.stage_over(&mut c);
                None
            }
            Doing::Stage(m, mut c) => match s.stage(&mut c, &limits(rng)) {
                Status::Ok if c.step == Step::Done => c.last.then_some(Doing::Written(Some(m), c.lsn)),
                Status::Ok => Some(Doing::Stage(m, c)),
                // Unless another is doing the same, the copy is as the source gave it.
                why => {
                    let fits = matches!(why, Status::Overloaded | Status::Migrating | Status::Moved);
                    assert!(fits || why == Status::VersionConflict, "{m:?}: {why:?}");
                    None
                }
            },
            Doing::Written(m, lsn) => match (s.settled_at(lsn).unwrap(), m) {
                (false, m) => Some(Doing::Written(m, lsn)),
                (true, Some(m)) => {
                    self.goes_on(m, if m.at == At::Prepared { At::Sealed } else { At::Staged });
                    None
                }
                (true, None) => None,
            },
        };
        self.nodes[n].doing.extend(next.map(|d| (now, d)));
    }

    fn any(&self, rng: &mut Rng) -> ObjectId {
        *self.known.keys().nth(rng.below(self.known.len() as u64) as usize).unwrap()
    }

    /// A client asks the owner, or whom it took for it.
    fn ask(&mut self, rng: &mut Rng) {
        let id = self.any(rng);
        let n = if rng.chance(80) { self.owner(id.slot()) } else { rng.below(3) as usize };
        if !self.shard(n).serves(id) {
            self.saw("refused");
            return;
        }
        let what = if rng.chance(5) { What::Delete } else { What::Deposit };
        let s = self.shard(n);
        let p = match what {
            What::Deposit => s.execute(id, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default()),
            What::Delete => {
                let all =
                    s.execute(id, OP_GET_BALANCE, &[], ExecOptions { allow_undurable: true, ..Default::default() });
                let Ok(r) = s.ready(all) else { return };
                if r.status == Status::Ok {
                    let b = i64::from_le_bytes(r.result[..8].try_into().unwrap());
                    if b > 0 {
                        return; // no account with money is deleted
                    }
                }
                s.delete(id, ExecOptions::default())
            }
        };
        let k = self.known.get_mut(&id).unwrap();
        match what {
            What::Deposit => k.tried += 1,
            What::Delete => k.deleting = true,
        }
        self.nodes[n].asked.push(Asked { id, what, p });
    }

    fn answer(&mut self, n: usize) {
        for a in std::mem::take(&mut self.nodes[n].asked) {
            let r = match self.shard(n).ready(a.p) {
                Ok(r) => r,
                Err(p) => {
                    self.nodes[n].asked.push(Asked { p, ..a });
                    continue;
                }
            };
            let k = self.known.get_mut(&a.id).unwrap();
            match (a.what, r.status) {
                (What::Deposit, Status::Ok) => k.done += 1,
                (What::Delete, Status::Ok) => k.deleted = true,
                (_, Status::NotFound) => assert!(k.deleting, "{} is gone", a.id),
                (What::Delete, Status::App) => {}
                (what, why) => panic!("{what:?} at node {n}: {why:?}"),
            }
        }
    }

    fn repeat(&mut self, rng: &mut Rng) {
        let Some(r) = self.repeats.take() else {
            let id = self.any(rng);
            let node = self.owner(id.slot());
            let s = self.shard(node);
            let p = s.open_session();
            let session = s.wait(p).id;
            self.known.get_mut(&id).unwrap().tried += 1;
            self.repeats = Some(Repeats { id, session: Seq { session, n: 1 }, node });
            return;
        };
        let opts = ExecOptions { session: Some(r.session), ..Default::default() };
        let s = self.shard(r.node);
        let p = s.execute(r.id, OP_DEPOSIT, &amount_args(1, 1), opts);
        if rng.chance(50) {
            self.repeats = Some(r); // the answer was lost
            return;
        }
        let said = self.shard(r.node).wait(p);
        match said.status {
            Status::Ok => {
                self.known.get_mut(&r.id).unwrap().done += 1;
                self.saw(if said.replayed { "repeated" } else { "numbered" });
            }
            // It did not run here and never will: the client may send it as a new one.
            Status::Moved => {
                self.known.get_mut(&r.id).unwrap().tried -= 1;
                self.saw("moved");
            }
            Status::Migrating => self.repeats = Some(r),
            Status::NotFound => assert!(self.known[&r.id].deleting),
            why => panic!("a repeat: {why:?}"),
        }
    }

    /// Whoever serves the slot has every write that was answered, and none twice.
    fn read(&mut self, rng: &mut Rng) {
        let id = self.any(rng);
        for n in 0..3 {
            if !self.shard(n).serves(id) {
                continue;
            }
            let s = self.shard(n);
            let p = s.execute(id, OP_GET_BALANCE, &[], ExecOptions::default());
            let r = s.wait(p);
            let k = &self.known[&id];
            match r.status {
                Status::Ok => {
                    let b = i64::from_le_bytes(r.result[..8].try_into().unwrap());
                    assert!((k.done..=k.tried).contains(&b), "{id} at node {n}: {b}, {k:?}");
                    assert!(!k.deleted, "{id} is back at node {n}");
                }
                why => assert!(why == Status::NotFound && k.deleting, "{id} at node {n}: {why:?}"),
            }
        }
    }

    fn check(&mut self) {
        for slot in SLOTS {
            let who: Vec<_> = (0..3).filter(|&n| self.shard(n).report_state(slot).serving).collect();
            assert!(who.len() <= 1, "slot {slot} is served by {who:?}");
        }
    }

    fn step(&mut self, rng: &mut Rng) {
        self.steps += 1;
        let n = rng.below(3) as usize;
        match rng.below(100) {
            0..16 => self.drive(rng),
            16..30 => self.take_in(rng),
            30..64 => self.work(n, rng),
            64..71 => self.ask(rng),
            71..75 => self.repeat(rng),
            75..85 => {
                self.shard(n).commit();
                self.answer(n);
            }
            85..92 => {
                let map = rng.below(self.maps.len() as u64) as usize;
                self.adopt(n, map);
            }
            92..98 => self.read(rng),
            98 if rng.chance(50) => {
                self.saw("crash");
                self.crash(n, rng);
            }
            _ => {}
        }
        self.check();
    }

    /// Everybody can talk again, and one driver ends what is open, then moves every slot once more.
    fn end(&mut self, rng: &mut Rng) {
        let all = self.maps.len() - 1;
        (0..3).for_each(|n| self.adopt(n, all));
        for round in 0..2 {
            for slot in SLOTS {
                if round == 1 {
                    let to = (self.owner(slot) as u16 + 1) % 3;
                    self.prepare(slot, to);
                }
                for turn in 0.. {
                    assert!(turn < 2000, "the move does not end: {:?}", self.under_way);
                    if self.under_way.is_none() {
                        break;
                    }
                    self.steps += 1;
                    self.drive(rng);
                    for n in 0..3 {
                        self.take_in(rng);
                        self.work(n, rng);
                        self.shard(n).commit();
                        self.answer(n);
                    }
                    self.check();
                }
                let (all, n) = (self.maps.len() - 1, self.owner(slot));
                (0..3).for_each(|n| self.adopt(n, all));
                let s = self.shard(n);
                let by = s.report_state(slot).state.by;
                if s.report_state(slot).state.phase == snc_core::slot::SEALED {
                    s.unseal(slot, by).unwrap();
                }
                let who = s.report_state(slot);
                assert!(who.serving, "nobody serves slot {slot}: {who:?}");
            }
        }
        for (n, node) in self.nodes.iter_mut().enumerate() {
            let s = node.shard.as_mut().unwrap();
            let p = s.lookup(EMAIL_INDEX, b"a", 1000, false);
            let found = s.wait(p).result;
            let mut found: Vec<_> = found.chunks(16).map(ObjectId::from_bytes).collect();
            found.sort();
            let accounts = s.objects().filter(|(id, o)| o.type_id == TYPE_ID && s.serves(**id));
            let mut live: Vec<_> = accounts.map(|(id, _)| *id).collect();
            live.sort();
            assert_eq!(found, live, "the index of node {n}");
            let held: usize = s.objects().map(|(_, o)| o.payload.len()).sum();
            assert_eq!(s.stats().payload_bytes, held as u64, "node {n}");
        }
        for id in self.known.keys().copied().collect::<Vec<_>>() {
            let n = self.owner(id.slot());
            assert!(self.shard(n).serves(id));
            let s = self.shard(n);
            let p = s.execute(id, OP_GET_BALANCE, &[], ExecOptions::default());
            let (r, k) = (s.wait(p), &self.known[&id]);
            let b = (r.status == Status::Ok).then(|| i64::from_le_bytes(r.result[..8].try_into().unwrap()));
            assert!(b.map_or(k.deleting, |b| !k.deleted && (k.done..=k.tried).contains(&b)), "{id}: {b:?}, {k:?}");
        }
    }
}

#[test]
fn a_slot_is_served_once_and_whole_whatever_happens_to_its_moves() {
    let worlds = std::env::var("SNC_WORLDS").map_or(60, |n| n.parse().unwrap());
    let mut seen = BTreeMap::new();
    for i in 0..worlds {
        let seed = seed().wrapping_add(i);
        let said = std::panic::catch_unwind(|| {
            let mut rng = Rng(seed);
            let mut w = World::new(seed.is_multiple_of(2));
            (0..3000).for_each(|_| w.step(&mut rng));
            w.end(&mut rng);
            w.seen
        });
        let Ok(said) = said else { panic!("SNC_SEED={seed} SNC_WORLDS=1") };
        said.into_iter().for_each(|(k, n)| *seen.entry(k).or_insert(0) += n);
    }
    println!("{seen:?}");
    for what in ["committed", "given up", "late", "refused", "crash", "repeated", "numbered", "moved"] {
        assert!(worlds < 8 || seen.get(what).is_some_and(|&n| n >= worlds / 4), "{what}: {seen:?}");
    }
}

/// Two groups, whose maps the test gives them, and five accounts in a slot of the first.
struct Two {
    map: Arc<Map>,
    nodes: [Shard; 2],
    dirs: Vec<TestDir>,
    ids: Vec<ObjectId>,
}

const SLOT: u16 = 7;

impl Two {
    fn new() -> Two {
        let groups = format!("127.0.0.1:{}:1,127.0.0.1:{}:1", free_ports(1), free_ports(1));
        let map = Arc::new(Map { epoch: 1, ..Map::new(parse(&groups).unwrap()).unwrap() });
        let dirs: Vec<_> = (0..2).map(|_| TestDir::new("moves-two")).collect();
        let mut nodes = [0, 1].map(|n| start(&dirs[n], &map, n));
        let s = &mut nodes[0];
        let make = |_| {
            let id = s.mint(|_, at| at == SLOT).unwrap();
            let p = s.create_as(id, TYPE_ID, &create_args(0, 1, b"a", b"b"));
            s.wait(p).id
        };
        let ids = (0..5).map(make).collect();
        Two { map, nodes, dirs, ids }
    }

    fn a(&mut self) -> &mut Shard {
        &mut self.nodes[0]
    }

    fn b(&mut self) -> &mut Shard {
        &mut self.nodes[1]
    }

    fn b_is_empty(&mut self) {
        self.dirs.push(TestDir::new("moves-two"));
        self.nodes[1] = start(self.dirs.last().unwrap(), &self.map, 1);
    }

    /// The slot is group `to`'s from `epoch` on, by that move (0: nobody says which).
    fn given(&mut self, to: u8, epoch: u64, by: u64) -> Arc<Map> {
        let mut map = Map::clone(&self.map);
        (map.epoch, map.group_of[usize::from(SLOT)]) = (epoch, to);
        if by != 0 {
            map.arrived[usize::from(SLOT)] = Arrival { by, epoch };
        }
        Arc::new(map)
    }

    fn chain(&mut self, by: u64, last: bool) -> Chain {
        let have = self.b().images(SLOT);
        let (images, sum) = self.a().export(SLOT, by, last, &have).unwrap();
        Chain::new((SLOT, by, 0, 2), last.then_some(sum), images)
    }

    fn seal(&mut self, by: u64) {
        self.a().seal(SLOT, by, 1, 2).unwrap();
        self.a().commit();
    }

    fn deposit(&mut self, n: usize) -> Status {
        let id = self.ids[n];
        let p = self.a().execute(id, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default());
        self.a().commit();
        self.a().wait(p).status
    }
}

fn start(dir: &TestDir, map: &Arc<Map>, group: usize) -> Shard {
    let cluster = Some(Home::new(map.clone(), group as u16, 0));
    let cfg = Config { segment_bytes: 5 << 20, cluster, ..Config::default() };
    let of = Shard::start(dir.path(), &leases(), &cfg, 1, |_| {}, |_| Box::new(|| {}));
    of.unwrap().1.remove(0)
}

const ONE: Limits = Limits { time: Duration::ZERO, bytes: 1, window: u64::MAX };
const ALL: Limits = Limits { time: Duration::MAX, bytes: u64::MAX, window: u64::MAX };

fn whole(s: &mut Shard, c: &mut Chain) -> Status {
    loop {
        let st = s.stage(c, &ALL);
        if st != Status::Ok || c.step == Step::Done {
            return st;
        }
    }
}

/// What a request finds here, and that it changed nothing.
fn refused(s: &mut Shard, c: &mut Chain) -> Status {
    let (before, lsn) = (s.report(SLOT), s.wal().unwrap().next_lsn());
    let st = whole(s, c);
    let after = s.report(SLOT);
    assert_eq!((before.state, before.live, lsn), (after.state, after.live, s.wal().unwrap().next_lsn()));
    st
}

#[test]
fn a_request_of_an_older_move_changes_nothing() {
    let mut t = Two::new();
    let early = [4, 5].map(|by| t.chain(by, false));
    let mut c = t.chain(5, false);
    assert_eq!((whole(t.b(), &mut c), c.put), (Status::Ok, 5));
    let all = t.a().export(SLOT, 5, false, &[]).unwrap().0;
    let mut c = Chain::new((SLOT, 5, 0, 2), None, all);
    assert_eq!((refused(t.b(), &mut c), c.put), (Status::Ok, 0), "it has them all");
    t.seal(5);
    let mut c = t.chain(5, true);
    assert_eq!(whole(t.b(), &mut c), Status::Ok);
    let staged = t.b().report(SLOT);
    assert_eq!((staged.state.phase, staged.state.by, staged.live), (3, 5, t.a().report(SLOT).live));
    assert_eq!(t.b().seal(SLOT, 9, 0, 3), Err(Status::Migrating), "it is still arriving");
    for mut c in early {
        assert_eq!(refused(t.b(), &mut c), Status::Migrating);
    }
    let again = |by: u64, count: u64| Chain::new((SLOT, by, 0, 2), Some((count, staged.state.digest)), Vec::new());
    assert_eq!(refused(t.b(), &mut again(4, 5)), Status::Migrating);
    assert_eq!(refused(t.b(), &mut again(5, 4)), Status::VersionConflict);
    let mut c = again(5, 5);
    assert_eq!((refused(t.b(), &mut c), c.live), (Status::Ok, staged.live));

    assert_eq!(t.a().seal(SLOT, 4, 1, 2), Err(Status::Migrating));
    assert_eq!(t.a().seal(SLOT, 6, 1, 2), Err(Status::Migrating));
    assert!(t.a().seal(SLOT, 5, 1, 2).is_ok());
    assert_eq!(t.a().unseal(SLOT, 4), Err(Status::Migrating));
    assert_eq!(t.a().unseal(SLOT, 6), Err(Status::Migrating));
    t.a().unseal(SLOT, 5).unwrap();
    assert!(t.a().unseal(SLOT, 5).is_ok());
    assert_eq!(t.a().seal(SLOT, 5, 1, 2), Err(Status::Migrating), "its seal was undone");
    assert_eq!(t.a().seal(SLOT, 4, 1, 2), Err(Status::Migrating), "older than that one");
    assert_eq!(t.deposit(0), Status::Ok);
    t.seal(6);
    let mut c = t.chain(6, true);
    assert_eq!((whole(t.b(), &mut c), c.put), (Status::Ok, 1));
}

#[test]
fn only_what_is_durable_leaves_before_the_seal_and_nothing_before_the_seal_is() {
    let mut t = Two::new();
    let (id, want) = (t.ids[0], t.ids.len());
    let _ = t.a().execute(id, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default());
    let new = t.a().mint(|_, at| at == SLOT).unwrap();
    let _ = t.a().create_as(new, TYPE_ID, &create_args(0, 1, b"a", b"b"));
    let (images, (n, _)) = t.a().export(SLOT, 5, false, &[]).unwrap();
    assert_eq!((images.len(), n), (want - 1, want as u64 - 1));
    assert!(images.iter().all(|i| i.id != id && i.id != new));
    let lsn = t.a().seal(SLOT, 5, 1, 2).unwrap();
    assert_eq!((t.a().sealed_at(SLOT, 5), t.a().settled_at(lsn)), (lsn, Ok(false)));
    assert_eq!(t.a().export(SLOT, 5, true, &[]).err(), Some(Status::Migrating));
    t.a().commit();
    assert_eq!(t.a().export(SLOT, 5, true, &[]).unwrap().0.len(), want + 1);
    assert_eq!(t.a().export(SLOT, 6, true, &[]).err(), Some(Status::Migrating));
}

#[test]
fn an_object_whose_id_is_from_no_lease_block_stays_where_it_is() {
    let mut t = Two::new();
    let id = (1..).map(|n| ObjectId::new(1, n)).find(|id| id.slot() == SLOT).unwrap();
    let p = t.a().create_as(id, TYPE_ID, &create_args(0, 1, b"a", b"b"));
    assert_eq!(t.a().wait(p).status, Status::Ok);
    assert_eq!(t.a().export(SLOT, 5, false, &[]).err(), Some(Status::Lineage));
    t.seal(5);
    assert_eq!(t.a().export(SLOT, 5, true, &[]).err(), Some(Status::Lineage));
}

#[test]
fn one_copy_at_a_time_and_a_newer_move_takes_over() {
    let mut t = Two::new();
    let [mut old, mut same, mut new, mut late] = [5, 5, 6, 5].map(|by| t.chain(by, false));
    for _ in 0..8 {
        assert_eq!(t.b().stage(&mut old, &ONE), Status::Ok);
    }
    assert!(old.put > 0 && old.put < 5, "{}", old.put);
    assert_eq!(t.b().stage(&mut same, &ONE), Status::Overloaded);
    assert_eq!(t.b().stage(&mut new, &ONE), Status::Ok);
    assert_eq!(refused(t.b(), &mut old), Status::Migrating);
    assert_eq!(t.b().stage(&mut late, &ONE), Status::Overloaded, "the newer one goes on");
    assert_eq!(whole(t.b(), &mut new), Status::Ok);
    // One that is over leaves the way free, also when it was given up.
    assert_eq!(t.b().stage(&mut late, &ONE), Status::Ok);
    t.b().stage_over(&mut late);
    let mut c = t.chain(5, false);
    assert_eq!((whole(t.b(), &mut c), c.live.0), (Status::Ok, 5));
}

#[test]
fn a_copy_never_changes_a_slot_that_is_served_there() {
    let mut t = Two::new();
    let mut c = t.chain(5, false);
    assert_eq!(refused(t.a(), &mut c), Status::Moved);
    let mut c = t.chain(5, false);
    for _ in 0..4 {
        assert_eq!(t.b().stage(&mut c, &ONE), Status::Ok);
    }
    let map = t.given(1, 2, 0);
    t.b().set_map(map.clone());
    assert!(t.b().report_state(SLOT).serving);
    assert_eq!(refused(t.b(), &mut c), Status::Moved);
    t.a().set_map(map);
    assert_eq!(t.a().seal(SLOT, 5, 1, 2), Err(Status::Moved));
}

#[test]
fn all_is_looked_at_before_anything_is_changed() {
    let mut t = Two::new();
    let mut c = t.chain(5, false);
    assert_eq!(whole(t.b(), &mut c), Status::Ok);
    assert_eq!(t.deposit(4), Status::Ok);
    let images = t.a().export(SLOT, 5, false, &[]).unwrap().0;
    let id = t.b().mint(|_, _| true).unwrap();
    type Spoil = fn(&mut Image);
    let spoils: [(Spoil, Status); 8] = [
        (|i| i.type_id = 1, Status::BadArgs),
        (|i| i.type_id = 999, Status::BadArgs),
        (|i| i.schema_ver += 1, Status::BadArgs),
        (|i| i.crc ^= 1, Status::BadArgs),
        (|i| i.payload.as_mut().unwrap().truncate(9), Status::BadArgs),
        (|i| i.payload = Some(Vec::new()), Status::BadArgs),
        (|i| (i.payload, i.version) = (None, i.version + 1), Status::VersionConflict),
        (|i| i.version = 0, Status::VersionConflict),
    ];
    for (n, (spoil, why)) in spoils.into_iter().enumerate() {
        let mut images = images.clone();
        spoil(images.last_mut().unwrap());
        assert_eq!(refused(t.b(), &mut Chain::new((SLOT, 5, 0, 2), None, images)), why, "case {n}");
    }
    let mut other = images.clone();
    other.last_mut().unwrap().id = id;
    assert_eq!(refused(t.b(), &mut Chain::new((SLOT, 5, 0, 2), None, other)), Status::BadArgs);
    // The last one names them all, and their digest.
    let (n, sum) = t.a().export(SLOT, 5, false, &[]).unwrap().1;
    let mut c = Chain::new((SLOT, 5, 0, 2), Some((n, sum ^ 1)), images.clone());
    assert_eq!((whole(t.b(), &mut c), t.b().report(SLOT).state.phase), (Status::VersionConflict, 0));
    let mut c = Chain::new((SLOT, 5, 0, 2), Some((n, sum)), images[1..].to_vec());
    assert_eq!((whole(t.b(), &mut c), t.b().report(SLOT).live.0), (Status::VersionConflict, 5));
}

/// Of the two placements, v1 says only the epoch of a commit and v2 also the move.
#[test]
fn a_staged_slot_is_served_from_its_own_commit_on() {
    for (by, epoch, serves, proof) in [
        (0, 1, false, "staged"),
        (0, 2, true, "ok"),
        (5, 2, true, "ok"),
        (6, 2, false, "missing"),
        (4, 2, false, "staged"),
    ] {
        let mut t = Two::new();
        t.seal(5);
        let mut c = t.chain(5, true);
        assert_eq!(whole(t.b(), &mut c), Status::Ok);
        t.b().commit();
        let map = if epoch == 1 { t.map.clone() } else { t.given(1, epoch, by) };
        for again in [false, true] {
            if again {
                // A start finds the same.
                t.b_is_empty();
                t.nodes[1] = start(&t.dirs[1], &map, 1);
            } else {
                t.b().set_map(map.clone());
                t.b().commit();
            }
            let r = t.b().report_state(SLOT);
            let proof = if epoch == 1 { "foreign" } else { proof };
            let phase = if serves { 1 } else { 3 };
            assert_eq!(
                (r.state.phase, r.serving, r.proof),
                (phase, serves, proof),
                "move {by} at {epoch}, again: {again}"
            );
            assert_eq!(t.b().unproven(), usize::from(proof == "missing"));
            let id = t.ids[0];
            assert_eq!(t.b().serves(id), serves);
        }
    }
    // A start with a map from before the move that made it active.
    let mut t = Two::new();
    t.seal(5);
    let mut c = t.chain(5, true);
    assert_eq!(whole(t.b(), &mut c), Status::Ok);
    let [now, old] = [5, 4].map(|by| t.given(1, 2, by));
    t.b().set_map(now);
    t.b().commit();
    t.b_is_empty();
    t.nodes[1] = start(&t.dirs[1], &old, 1);
    let r = t.b().report_state(SLOT);
    assert_eq!((r.state.phase, r.serving, r.proof), (1, false, "stale-map"));
    // By a move that is not known here at all.
    let mut t = Two::new();
    let map = t.given(1, 2, 5);
    t.b().set_map(map);
    assert_eq!((t.b().report_state(SLOT).proof, t.b().unproven()), ("missing", 1));
}

/// A turn ends when it has done enough, and the next waits until not too much is on its way to the disk.
#[test]
fn a_copy_is_made_in_turns_and_waits_for_the_disk() {
    let mut t = Two::new();
    let size = t.a().export(SLOT, 5, false, &[]).unwrap().0[0].payload.as_ref().unwrap().len();
    let record = snc_core::wal::record_size(size) as u64;
    for (bytes, each) in [(1, 1), (record, 1), (record + 1, 2), (u64::MAX, 5)] {
        t.b_is_empty();
        let most = Limits { time: Duration::from_secs(9), bytes, window: u64::MAX };
        let mut c = t.chain(5, false);
        let mut puts = Vec::new();
        while c.step != Step::Done {
            let before = c.put;
            assert_eq!(t.b().stage(&mut c, &most), Status::Ok);
            puts.extend(Some(c.put - before).filter(|n| *n != 0));
        }
        let first = (0..5).step_by(each).map(|n| (5 - n as u64).min(each as u64)).collect::<Vec<_>>();
        assert_eq!(puts, first, "{bytes} bytes");
        assert_eq!((c.bytes, c.unsynced()), (5 * record, 5 * record));
        for (window, lsn) in [(5 * record, 0), (4 * record, 1), (2 * record, 3), (2 * record - 1, 4), (0, 5)] {
            let first = c.lsn - 4;
            let want = if lsn == 0 { c.until(window) } else { first + lsn - 1 };
            assert_eq!(c.until(window), want, "window {window}");
        }
    }
    t.b_is_empty();
    let most = Limits { time: Duration::from_secs(9), bytes: u64::MAX, window: 2 * record };
    let mut c = t.chain(5, false);
    while c.put == 0 {
        assert_eq!(t.b().stage(&mut c, &most), Status::Ok);
    }
    assert_eq!(c.put, 3, "past the window it stops");
    t.b().commit();
    assert_eq!((t.b().stage(&mut c, &most), c.put, c.unsynced()), (Status::Ok, 5, 2 * record));
}

/// Much is left here of a slot that comes with little, or with nothing.
#[test]
fn what_is_left_of_a_slot_goes_in_turns_too() {
    const LEFT: usize = 30_000;
    let mut t = Two::new();
    let old = |t: &mut Two| {
        t.b_is_empty();
        let p = t.a().export(SLOT, 5, false, &[]).unwrap().0.remove(0);
        let images = (0..LEFT).map(|_| Image { id: t.a().mint(|_, at| at == SLOT).unwrap(), ..p.clone() }).collect();
        assert_eq!(whole(t.b(), &mut Chain::new((SLOT, 5, 0, 2), None, images)), Status::Ok);
        t.b().commit();
    };
    for (kept, disturbed) in [(5, false), (0, false), (5, true)] {
        old(&mut t);
        if disturbed {
            // A session whose slot is that one: this group has none at the moment.
            let none = Map { epoch: 2, group_of: [0; 4096], ..Map::clone(&t.map) };
            t.b().set_map(Arc::new(none));
            let some = |s: &mut Shard| {
                let all: Vec<_> = (0..1000).map(|_| s.open_session()).collect();
                s.commit();
                all.into_iter().any(|p| s.wait(p).id.slot() == SLOT)
            };
            while !some(t.b()) {}
            let back = Map { epoch: 3, ..Map::clone(&t.map) };
            t.b().set_map(Arc::new(back));
        }
        let (id, other) = (t.ids[0], t.b().mint(|s, at| s.home().unwrap().serves(at)).unwrap());
        let p = t.b().create_as(other, TYPE_ID, &create_args(0, 1, b"a", b"b"));
        t.b().wait(p);
        let (images, sum) = t.a().export(SLOT, 5, false, &[]).unwrap();
        let (images, sum) = if kept == 0 { (Vec::new(), (0, 0)) } else { (images, sum) };
        let mut c = Chain::new((SLOT, 6, 0, 2), Some(sum), images);
        let (mut turns, mut served) = (BTreeMap::new(), 0);
        while c.step != Step::Done {
            let step = c.step;
            assert_eq!(t.b().stage(&mut c, &ONE), Status::Ok);
            *turns.entry(step).or_insert(0) += 1;
            if turns.values().sum::<usize>() % 100 == 0 {
                let p = t.b().execute(other, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default());
                t.b().commit();
                assert_eq!(t.b().wait(p).status, Status::Ok);
                served += 1;
            }
            if disturbed && turns.get(&Step::Scan) == Some(&(LEFT / 2)) {
                t.b().expire_sessions(u32::MAX, 0);
                t.b().commit();
            }
        }
        let scans = LEFT + kept + if disturbed { LEFT / 2 } else { 0 };
        assert!((scans + LEFT / 4096..scans + 40).contains(&turns[&Step::Scan]), "{turns:?}");
        assert!(served > LEFT / 100, "{served}");
        assert_eq!((c.dropped, c.live), (LEFT as u64, sum));
        t.b().commit();
        let r = t.b().report(SLOT);
        assert_eq!((r.state.phase, r.live, r.durable), (3, sum, true));
        // So it is after a crash.
        t.b_is_empty();
        t.nodes[1] = start(&t.dirs[t.dirs.len() - 2], &t.map, 1);
        let r = t.b().report(SLOT);
        assert_eq!((r.state.phase, r.live), (3, sum));
        assert_eq!(t.b().images(SLOT).iter().any(|i| i.id == id), kept > 0);
    }
}

/// A group with one slot, which leaves: its clients wait for what comes of that, and are not sent back to it.
#[test]
fn a_create_waits_while_the_only_slot_is_sealed() {
    let mut t = Two::new();
    let mut map = Map { epoch: 2, group_of: [1; 4096], ..Map::clone(&t.map) };
    map.group_of[usize::from(SLOT)] = 0;
    t.a().set_map(Arc::new(map));
    let p = t.a().open_session();
    let session = t.a().wait(p).id;
    let ask = |t: &mut Two, n: u64| {
        let args = create_args(0, 1, b"a", b"b");
        let all =
            [t.a().create(TYPE_ID, &args), t.a().create_in(Seq { session, n }, ObjectId::NULL, TYPE_ID, 0, &args)];
        t.a().commit();
        all.map(|p| t.a().wait(p))
            .map(|r| (r.status, r.id.is_null() != (r.id.slot() == SLOT && r.status == Status::Ok), r.result))
    };
    assert!(ask(&mut t, 1).iter().all(|r| r.0 == Status::Ok && r.1));
    t.seal(5);
    let to_1 = [2u64.to_le_bytes(), 1u64.to_le_bytes()].concat();
    assert_eq!(ask(&mut t, 2), [0, 1].map(|_| (Status::Migrating, true, to_1.clone())));
    t.a().unseal(SLOT, 5).unwrap();
    assert!(ask(&mut t, 2).iter().all(|r| r.0 == Status::Ok && r.1));
}

/// Its shards do one after another what they are told together.
struct InTurn(RefCell<Vec<Shard>>);

fn goes_by(s: &Shard) -> u64 {
    s.home().unwrap().map.epoch
}

impl InTurn {
    fn resumed(&self) -> Vec<u64> {
        self.0.borrow().iter().map(|s| s.stats().resume_triggers).collect()
    }

    fn sent_again(&self) -> u64 {
        self.0.borrow().iter().map(|s| s.stats().resumed).sum()
    }

    /// Every shard's worker runs until nobody has anything to do.
    fn settle(&self) {
        let mut all = self.0.borrow_mut();
        let mut did = true;
        while did {
            did = false;
            for from in 0..all.len() {
                did |= all[from].run_follow_ups();
                all[from].commit();
                for to in (0..all.len()).filter(|&to| to != from) {
                    let p = all[from].parcel(to as u16);
                    if !p.is_empty() {
                        all[to].arrive(from as u16, p);
                        did = true;
                    }
                }
            }
        }
    }
}

impl Team for InTurn {
    fn each<R: Send + 'static>(&self, f: impl Fn(&mut Shard) -> R + Clone + Send + 'static) -> Vec<R> {
        let (triggers, sent) = (self.resumed(), self.sent_again());
        let one = |n: usize| {
            let r = f(&mut self.0.borrow_mut()[n]);
            // Its worker goes on, whatever the others do.
            self.0.borrow_mut()[n].run_follow_ups();
            let all = self.0.borrow();
            let same = all.iter().all(|s| goes_by(s) == goes_by(&all[0]));
            drop(all);
            let quiet = self.resumed() == triggers && self.sent_again() == sent;
            assert!(same || quiet, "shard {n} sends again while another goes by an older map");
            r
        };
        (0..triggers.len()).map(one).collect()
    }
}

/// AFR-G-38.
#[test]
fn no_shard_sends_again_by_a_map_that_another_lacks() {
    let dir = TestDir::new("moves-team");
    let groups = format!("127.0.0.1:{}:3,127.0.0.1:{}:3", free_ports(3), free_ports(3));
    let mut map = Map::new(parse(&groups).unwrap()).unwrap();
    map.epoch = 1;
    let cluster = Some(Home::new(Arc::new(map.clone()), 0, 0));
    let cfg = Config { segment_bytes: 5 << 20, cluster, ..Config::default() };
    let (_, all) = Shard::start(dir.path(), &leases(), &cfg, 3, |_| {}, |_| Box::new(|| {})).unwrap();
    let team = InTurn(RefCell::new(all));
    let before = team.resumed();
    (map.epoch, map.group_of[usize::from(SLOT)]) = (2, 1);
    adopt_map(&team, &Arc::new(map));
    assert!(team.0.borrow().iter().all(|s| goes_by(s) == 2));
    assert_eq!(team.resumed(), before.iter().map(|n| n + 1).collect::<Vec<_>>());
}

/// AFR-G-38, for what the map itself sets going: a slot arrives with a transfer that is not finished, or its shard was
/// still sending others again.
#[test]
fn an_arrived_slot_sends_nothing_again_by_a_map_that_another_shard_lacks() {
    let mut t = Two::new();
    let dir = TestDir::new("moves-arrives");
    let cluster = Some(Home::new(t.map.clone(), 1, 0));
    let cfg = Config { segment_bytes: 5 << 20, cluster, ..Config::default() };
    let (_, mut all) = Shard::start(dir.path(), &leases(), &cfg, 3, |_| {}, |_| Box::new(|| {})).unwrap();
    let open = |s: &mut Shard, id| {
        let p = s.execute(id, OP_GET, &[], ExecOptions::default());
        open_transfers(&s.wait(p).result)
    };
    let mut make = |shard: usize, balance| {
        let p = all[shard].create(TYPE_ID, &create_args(balance, 1, b"", b""));
        all[shard].wait(p).id
    };
    let to = [make(0, 0), make(2, 0)];
    let from = t.ids[0];
    assert_eq!((t.deposit(0), t.deposit(0)), (Status::Ok, Status::Ok));
    for to in to {
        let p = t.a().execute(from, OP_TRANSFER, &transfer_args(to, 1, 7), ExecOptions::default());
        t.a().commit();
        assert_eq!(t.a().wait(p).status, Status::Ok);
    }
    assert_eq!(open(t.a(), from), 2);
    t.seal(5);
    let mut c = t.chain(5, true);
    let at = usize::from(SLOT % 3);
    assert_eq!(whole(&mut all[at], &mut c), Status::Ok);
    for s in &mut all {
        s.commit();
    }
    let team = InTurn(RefCell::new(all));
    team.settle();
    for (epoch, under_way) in [(2, false), (3, true)] {
        if under_way {
            team.0.borrow_mut()[at].map_changed();
        }
        let before = team.sent_again();
        adopt_map(&team, &t.given(1, epoch, 5));
        assert!(team.0.borrow()[at].serves(from));
        assert!(team.sent_again() > before, "once every shard has it");
    }
    team.settle();
    let mut all = team.0.into_inner();
    for (shard, to) in [(0, to[0]), (2, to[1])] {
        let p = all[shard].execute(to, OP_GET_BALANCE, &[], ExecOptions::default());
        assert_eq!(all[shard].wait(p).result[..8], 1i64.to_le_bytes(), "the transfer arrived once");
    }
    assert_eq!(open(&mut all[at], from), 0);
}
