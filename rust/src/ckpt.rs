//! Checkpoints (docs/formats/CHECKPOINT.md): one part for each stream, the manifest that names them, and the switch of
//! the superblock to them (spec section 12, steps 1 to 5; CC-1 to CC-5).

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::clock::now_ns;
use crate::cluster::Home;
use crate::crc32c::crc32c;
use crate::id::{ObjectId, SLOTS};
use crate::node::{failed, put};
use crate::part::{PartFile, SyncTokens};
use crate::promote::Order;
use crate::readiness::Held;
use crate::replica::Line;
use crate::seed::{Kept, Seeds};
use crate::shard::{DEFAULT_SEGMENT_BYTES, Halt, OpenError, Shard, owner};
use crate::space::{self, Superblock};
use crate::types::CATALOG;
use crate::wal::{self, BLOCK, FORMAT, MAX_SHARDS, RecType, Record, fatal, fault, sync_dir};
use crate::xxh3::hash;

pub(crate) const PART_MAGIC: &[u8; 8] = b"SNCCKP01";
const MANIFEST_MAGIC: &[u8; 8] = b"SNCMANI1";

/// Every stream's file: its number is its place in the manifest.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Part {
    pub objects: u64,
    pub bytes: u64,
    pub digest: u64,
}

/// One entry of `start_lsn` and one of `parts` for each shard.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Manifest {
    pub seq: u64,
    /// Of the slot map: how often the number of shards changed.
    pub epoch: u32,
    /// Where the replay of each stream begins.
    pub start_lsn: Vec<u64>,
    pub parts: Vec<Part>,
}

pub(crate) fn dir_of(dir: &Path, seq: u64) -> PathBuf {
    dir.join("ckpt").join(format!("{seq:016x}"))
}

fn part_path(ckpt: &Path, stream: u16) -> PathBuf {
    ckpt.join(format!("part-{stream:03}.ckpt"))
}

/// Fields of a manifest, one after another.
struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn num(&mut self, bytes: usize) -> Option<u64> {
        let mut b = [0; 8];
        b[..bytes].copy_from_slice(self.take(bytes)?);
        Some(u64::from_le_bytes(b))
    }
}

type Type = (u32, u16, Vec<u8>);

impl Manifest {
    pub fn shards(&self) -> u16 {
        self.parts.len() as u16
    }

    pub fn encode(&self, uuid: &[u8; 16]) -> Vec<u8> {
        let n = self.shards();
        let mut b = [&MANIFEST_MAGIC[..], &FORMAT.to_le_bytes(), &self.seq.to_le_bytes(), uuid].concat();
        b.extend([&n.to_le_bytes()[..], &self.epoch.to_le_bytes(), &n.to_le_bytes()].concat());
        b.extend((0..SLOTS as u16).flat_map(|slot| (slot % n).to_le_bytes()));
        b.extend(u32::from(n).to_le_bytes());
        b.extend(self.start_lsn.iter().flat_map(|l| l.to_le_bytes()));
        b.extend((CATALOG.len() as u32).to_le_bytes());
        for (id, ver, name) in CATALOG {
            b.extend([&id.to_le_bytes()[..], &ver.to_le_bytes(), &(name.len() as u16).to_le_bytes()].concat());
            b.extend(name.as_bytes());
        }
        b.extend(u32::from(n).to_le_bytes());
        for (s, p) in (0u16..).zip(&self.parts) {
            b.extend(s.to_le_bytes());
            b.extend([p.objects, p.bytes, p.digest].iter().flat_map(|v| v.to_le_bytes()));
        }
        b.extend(crc32c(&b).to_le_bytes());
        b
    }

    /// The manifest of checkpoint `seq` of the space `uuid`, and the types it was written with. Nothing if a byte of it
    /// is wrong, or it does not describe one stream and one part for each shard under the one slot map there is.
    fn decode(b: &[u8], seq: u64, uuid: &[u8; 16]) -> Option<(Manifest, Vec<Type>)> {
        let (body, crc) = b.split_last_chunk::<4>()?;
        if *crc != crc32c(body).to_le_bytes() {
            return None;
        }
        let mut i = In(body);
        let head =
            i.take(8)? == MANIFEST_MAGIC && i.num(2)? == u64::from(FORMAT) && i.num(8)? == seq && i.take(16)? == uuid;
        let n = i.num(2)?;
        let epoch = i.num(4)? as u32;
        if !head || n == 0 || n > u64::from(MAX_SHARDS) || i.num(2)? != n {
            return None;
        }
        for slot in 0..SLOTS as u64 {
            if i.num(2)? != slot % n {
                return None;
            }
        }
        if i.num(4)? != n {
            return None;
        }
        let start_lsn = (0..n).map(|_| i.num(8)).collect::<Option<_>>()?;
        let types = (0..i.num(4)?)
            .map(|_| {
                let (id, ver, len) = (i.num(4)?, i.num(2)?, i.num(2)?);
                Some((id as u32, ver as u16, i.take(len as usize)?.to_vec()))
            })
            .collect::<Option<_>>()?;
        if i.num(4)? != n {
            return None;
        }
        let part = |s| {
            let its = i.num(2)? == s;
            its.then_some(Part { objects: i.num(8)?, bytes: i.num(8)?, digest: i.num(8)? })
        };
        let parts = (0..n).map(part).collect::<Option<_>>()?;
        i.0.is_empty().then_some((Manifest { seq, epoch, start_lsn, parts }, types))
    }

    pub fn read(dir: &Path, seq: u64, uuid: &[u8; 16]) -> Result<Manifest, OpenError> {
        let file = read_file(&dir_of(dir, seq).join("manifest"))?;
        let Some((m, types)) = file.and_then(|b| Manifest::decode(&b, seq, uuid)) else {
            return Err(OpenError::Storage("superblock names a checkpoint with no valid manifest".into()));
        };
        for (id, ver, name) in types {
            if !CATALOG.iter().any(|t| (t.0, t.1, t.2.as_bytes()) == (id, ver, &name)) {
                let name = String::from_utf8_lossy(&name);
                return Err(OpenError::Unsupported(format!(
                    "type catalog mismatch for type {id} ({name}): refusing to start"
                )));
            }
        }
        Ok(m)
    }

    /// Delivers the images of stream `s`.
    pub fn load(&self, dir: &Path, s: u16, uuid: &[u8; 16], mut f: impl FnMut(&Record)) -> Result<(), OpenError> {
        let path = part_path(&dir_of(dir, self.seq), s);
        let bad = |what: &str| Err(OpenError::Storage(format!("{what}: {}", path.display())));
        let Some(b) = read_file(&path)? else { return bad("missing checkpoint part") };
        let Some((head, body)) = b.split_at_checked(BLOCK) else { return bad("short checkpoint part") };
        let Some((start_lsn, _)) = wal::header_ok(PART_MAGIC, head, s, uuid).filter(|h| h.1 == self.seq) else {
            return bad("bad checkpoint part header");
        };
        let want = self.parts[usize::from(s)];
        let differs = || Err(OpenError::Storage("checkpoint part differs from its manifest".into()));
        if start_lsn != self.start_lsn[usize::from(s)] || body.len() as u64 != want.bytes || hash(body) != want.digest {
            return differs();
        }
        let (mut rest, mut objects) = (body, 0);
        while !rest.is_empty() {
            let Some((r, len)) = wal::decode(rest) else { return bad("corrupt checkpoint part") };
            if r.rec_type != RecType::Image {
                return bad("non-image in part");
            }
            f(&r);
            objects += 1;
            rest = &rest[len..];
        }
        if objects == want.objects { Ok(()) } else { differs() }
    }
}

/// None if it cannot be opened, as in C++.
fn read_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let Ok(mut f) = File::open(path) else { return Ok(None) };
    let mut b = Vec::new();
    f.read_to_end(&mut b).map_err(failed("read failed:", path))?;
    Ok(Some(b))
}

/// A checkpoint being written: nothing names it yet.
#[derive(Clone)]
pub struct Place {
    path: PathBuf,
    pub(crate) seq: u64,
    pub(crate) uuid: [u8; 16],
    /// The directory stays this engine's until the last part is closed.
    _lock: Arc<File>,
}

impl Place {
    pub fn part(&self, stream: u16) -> PathBuf {
        part_path(&self.path, stream)
    }
}

/// A part that is written and synced.
pub struct Done {
    pub(crate) stream: u16,
    pub(crate) start_lsn: u64,
    pub(crate) part: Part,
}

/// Where the node's checkpoint is: 0 none, 1 the shards write their parts, 2 it becomes the space's, 3 what it replaces
/// goes. Times as in `clock`; the lengths are the last one's.
#[derive(Default)]
pub struct Progress {
    pub phase: AtomicU64,
    pub seq: AtomicU64,
    pub started_ns: AtomicU64,
    pub last_shards_us: AtomicU64,
    pub last_commit_us: AtomicU64,
    pub last_reclaim_us: AtomicU64,
    pub last_total_us: AtomicU64,
    pub completed: AtomicU64,
    /// Where a start now would begin to read each stream; 0 without a space on disk.
    pub start_lsn: Vec<AtomicU64>,
    /// Of each stream, the first LSN that a standby may still want; `u64::MAX` for none.
    pub(crate) keep: Vec<AtomicU64>,
    /// What the standby that is linked has shown to hold; 0 without one.
    pub(crate) held: Vec<AtomicU64>,
    pub(crate) seeds: Seeds,
    /// The space's, for the other node and the admin port. Each shard has its own copy, which changes first.
    pub term: AtomicU64,
    pub standby: AtomicBool,
    /// From when a promotion begins until it is over.
    pub promoting: AtomicBool,
    /// The lease authority of the space; 0: not known.
    pub lineage: AtomicU64,
    /// Of the placement map; 1 outside a cluster.
    pub epoch: AtomicU64,
    /// The highest that another group sent a follow-up under, or what its low half shows of it.
    pub epoch_seen: AtomicU64,
    /// The lease block it holds.
    pub block: Mutex<(u64, u64)>,
    /// Of a primary with witnesses.
    pub record: Held,
    /// This primary was replaced.
    pub fenced: AtomicBool,
    /// Shards whose standby has not yet shown to hold what this start recovered.
    pub(crate) unproven: AtomicU16,
    pub tokens: Arc<SyncTokens>,
    /// Of a standby, the highest lease of an ID that it was sent.
    pub(crate) lease_seen: AtomicU64,
}

impl Progress {
    pub(crate) fn new(start_lsn: &[u64], sync_tokens: u32, home: Option<&Home>) -> Progress {
        let of_each = |n: u64| start_lsn.iter().map(|_| n.into()).collect();
        let (keep, held) = (of_each(u64::MAX), of_each(0));
        let start_lsn = start_lsn.iter().map(|&l| l.into()).collect();
        let (tokens, epoch) = (Arc::new(SyncTokens::new(sync_tokens)), home.map_or(1, |h| h.map.epoch).into());
        Progress { start_lsn, keep, held, tokens, epoch, ..Progress::default() }
    }

    pub(crate) fn is(&self, term: u64, standby: bool, block: (u64, u64)) {
        self.term.store(term, Relaxed);
        self.standby.store(standby, Relaxed);
        *self.block.lock().unwrap() = block;
    }

    fn began(&self, seq: u64, at: u64) {
        self.seq.store(seq, Relaxed);
        self.started_ns.store(at, Relaxed);
        self.phase.store(1, Relaxed);
    }

    /// The checkpoint this start took before there were shards.
    pub(crate) fn count_first(&self, took: Duration) {
        self.seq.store(1, Relaxed);
        self.last_total_us.store(took.as_micros() as u64, Relaxed);
        self.completed.store(1, Relaxed);
        self.start_lsn.iter().for_each(|_| self.tokens.count_one());
    }

    /// `t`: when each phase began, and the end.
    fn ended(&self, t: [u64; 4]) {
        let us = |from: usize, to: usize| (t[to] - t[from]) / 1000;
        self.last_shards_us.store(us(0, 1), Relaxed);
        self.last_commit_us.store(us(1, 2), Relaxed);
        self.last_reclaim_us.store(us(2, 3), Relaxed);
        self.last_total_us.store(us(0, 3), Relaxed);
        self.completed.fetch_add(1, Relaxed);
        self.started_ns.store(0, Relaxed);
        self.phase.store(0, Relaxed);
    }
}

/// Where the next checkpoint goes: an empty directory, whatever one cut short had left there.
fn place(dir: &Path, sb: &Superblock, lock: &Arc<File>) -> io::Result<Place> {
    let seq = sb.active_ckpt + 1;
    let path = dir_of(dir, seq);
    match fs::remove_dir_all(&path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    wal::make_dirs(&path)?;
    Ok(Place { path, seq, uuid: sb.uuid, _lock: lock.clone() })
}

/// Makes the parts the space's checkpoint (C6): its files durable under their names, then the manifest, then the
/// superblock.
fn commit(dir: &Path, sb: &mut Superblock, epoch: u32, at: &Place, parts: &mut [Done]) -> io::Result<()> {
    parts.sort_unstable_by_key(|d| d.stream);
    sync_dir(&at.path)?;
    let start_lsn = parts.iter().map(|d| d.start_lsn).collect();
    let m = Manifest { seq: at.seq, epoch, start_lsn, parts: parts.iter().map(|d| d.part).collect() };
    put(&at.path, "manifest", &m.encode(&sb.uuid))?;
    sync_dir(&dir.join("ckpt"))?;
    sb.active_ckpt = at.seq;
    space::write(dir, sb)
}

/// Segments of a stream that stay for a standby: 16 GiB, as in C++.
const KEPT: usize = ((16 << 30) / DEFAULT_SEGMENT_BYTES) as usize;

/// Only then go the older one and the log segments below this one's start (C10), which are counted.
fn reclaim(dir: &Path, sb: &Superblock, parts: &[Done], kept: &Kept) -> io::Result<u64> {
    let all = dir.join("ckpt");
    for e in fs::read_dir(&all)? {
        let name = e?.file_name();
        let seq = name.to_str().and_then(|n| u64::from_str_radix(n, 16).ok());
        if seq != kept.checkpoint && seq.is_some_and(|q| q < sb.active_ckpt && dir_of(dir, q) == all.join(&name)) {
            // One that stays is tried again next time.
            let _ = fault("ckpt-remove").and_then(|_| fs::remove_dir_all(all.join(name)));
        }
    }
    sync_dir(&all)?;
    let keep = |s: u16| (kept.log.get(usize::from(s)).copied().unwrap_or(u64::MAX), KEPT);
    parts.iter().map(|d| wal::reclaim(dir, d.stream, &sb.uuid, d.start_lsn, keep(d.stream), false)).sum()
}

/// The first checkpoint of a new space: nothing in it, and every stream begins at LSN 1.
pub(crate) fn first(dir: &Path, sb: &mut Superblock, shards: u16, lock: &Arc<File>) -> io::Result<()> {
    let at = place(dir, sb, lock)?;
    let files: Vec<PartFile> = (0..shards).map(|s| PartFile::new(&at, s)).collect();
    let mut parts: Vec<Done> = (0..).zip(files).map(|(s, f)| f.empty(&at, s)).collect();
    commit(dir, sb, 1, &at, &mut parts)?;
    reclaim(dir, sb, &parts, &Kept::default()).map(drop)
}

/// Checkpoints that a test has wait: with every part on disk before the commit, or before a part's sync is known.
pub struct Holds {
    pub commit: AtomicBool,
    pub sync: AtomicBool,
    /// One waits before its commit.
    pub reached: AtomicBool,
}

pub static HELD: Holds =
    Holds { commit: AtomicBool::new(false), sync: AtomicBool::new(false), reached: AtomicBool::new(false) };

pub(crate) fn wait_while(held: &AtomicBool) {
    while held.load(Relaxed) {
        thread::sleep(Duration::from_millis(1));
    }
}

/// Takes the checkpoints of a space that is open, and changes its role: the one writer of its superblock.
pub struct Checkpointer {
    pub(crate) dir: PathBuf,
    pub(crate) sb: Superblock,
    pub(crate) shards: u16,
    epoch: u32,
    lock: Arc<File>,
    pub(crate) progress: Arc<Progress>,
    pub(crate) line: Arc<Line>,
    /// What `orders` were given; for the thread that takes the checkpoints.
    pub asked: Option<Receiver<Order>>,
    pub(crate) halt: Option<Halt>,
    /// How long the start's own checkpoint took, if it needed one.
    pub first: Option<Duration>,
    /// Whether the start changed the number of shards.
    pub remapped: bool,
}

impl Checkpointer {
    pub(crate) fn new(
        dir: &Path,
        sb: Superblock,
        (shards, epoch): (u16, u32),
        lock: Arc<File>,
        (progress, line): (Arc<Progress>, Arc<Line>),
    ) -> Checkpointer {
        Checkpointer {
            dir: dir.to_owned(),
            sb,
            shards,
            epoch,
            lock,
            progress,
            line,
            asked: None,
            halt: None,
            first: None,
            remapped: false,
        }
    }

    /// `begin` has every shard begin its part (`Shard::begin_checkpoint`). Returns once the checkpoint is the space's, with
    /// the number of objects in it and of log segments it let go.
    pub fn take(&mut self, begin: impl FnOnce(&Place, Sender<Done>)) -> (u64, u64) {
        let p = &self.progress;
        let mut t = [now_ns(); 4];
        p.began(self.sb.active_ckpt + 1, t[0]);
        let at = place(&self.dir, &self.sb, &self.lock).unwrap_or_else(|e| fatal("starting a checkpoint", e));
        let (done, parts) = channel();
        begin(&at, done);
        let mut parts: Vec<Done> = parts.iter().take(self.shards.into()).collect();
        if parts.len() < self.shards.into() {
            return (0, 0); // a shard is gone
        }
        if HELD.commit.load(Relaxed) {
            HELD.reached.store(true, Relaxed);
            wait_while(&HELD.commit);
            HELD.reached.store(false, Relaxed);
        }
        t[1] = now_ns();
        p.phase.store(2, Relaxed);
        // A checkpoint lets go of the records of deleted objects, and their IDs are never given out again.
        self.sb.next_lease = self.sb.next_lease.max(p.lease_seen.load(Relaxed) + 1);
        let r = commit(&self.dir, &mut self.sb, self.epoch, &at, &mut parts);
        r.unwrap_or_else(|e| fatal("checkpoint", e));
        t[2] = now_ns();
        parts.iter().zip(&p.start_lsn).for_each(|(d, l)| l.store(d.start_lsn, Relaxed));
        p.phase.store(3, Relaxed);
        let kept = p.seeds.committed(self.sb, &p.keep, &p.held);
        let deleted = reclaim(&self.dir, &self.sb, &parts, &kept).unwrap_or_else(|e| fatal("checkpoint", e));
        t[3] = now_ns();
        p.ended(t);
        (parts.iter().map(|d| d.part.objects).sum(), deleted)
    }

    /// `take`, with shards no thread serves yet.
    pub fn take_from(&mut self, shards: &mut [Shard]) -> (u64, u64) {
        self.take(|at, done| {
            shards.iter_mut().for_each(|s| s.begin_checkpoint(at, done.clone()));
            drop(done);
            while shards.iter().any(Shard::checkpointing) {
                let mut did = false;
                for s in shards.iter_mut() {
                    s.commit();
                    did |= s.step_checkpoint();
                }
                if !did {
                    thread::yield_now();
                }
            }
        })
    }
}

/// The shard that owns an object must be the one whose files hold it.
pub(crate) fn check_owner(id: ObjectId, stream: u16, shards: u16) -> Result<(), OpenError> {
    if owner(id, shards) == stream {
        return Ok(());
    }
    Err(OpenError::Storage("record in the wrong shard's stream".into()))
}
