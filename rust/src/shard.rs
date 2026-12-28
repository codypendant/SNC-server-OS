use std::collections::VecDeque;
use std::fs::{self, TryLockError};
use std::hint::black_box;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::id::{IdMap, Minter, ObjectId};
use crate::lease::{Block, FIRST_BLOCK_LEASE, Leases};
use crate::node;
use crate::space::{self, Superblock};
use crate::types::{Apply, OpDesc, Reject, Status, TypeDesc, largest_record, op_desc, type_desc};
use crate::wal::{self, Notify, RecType, Record, Writer};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Durability {
    #[default]
    Durable,
    Applied,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ExecOptions {
    /// 0 = unconditional.
    pub expected_version: u64,
    pub durability: Durability,
    /// Answer a read, or any refusal, without waiting for the object's last write to be durable.
    pub allow_undurable: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reply {
    pub status: Status,
    pub app_code: u16,
    pub version: u64,
    pub durable: bool,
    pub id: ObjectId,
    pub result: Vec<u8>,
}

/// A reply that may be released only once the WAL is durable through `wait_lsn` (C1).
/// Only `Shard::ready` and `Shard::wait` turn it into a `Reply`.
#[must_use]
#[derive(Debug)]
pub struct Pending {
    reply: Reply,
    wait_lsn: u64,
    /// Counted among the shard's waiters.
    held: bool,
}

impl Pending {
    /// The record whose commit it waits for; 0 for none.
    pub fn wait_lsn(&self) -> u64 {
        self.wait_lsn
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Object {
    pub type_id: u32,
    pub schema_ver: u16,
    pub version: u64,
    pub payload: Vec<u8>,
    last_lsn: u64,
    deleted: bool,
}

impl Object {
    /// The record's LSN; 1 in memory.
    fn log(&mut self, wal: &mut Option<Writer>, rec_type: RecType, id: ObjectId) -> u64 {
        let append =
            |w: &mut Writer| w.append(rec_type, self.type_id, id, self.version, self.schema_ver, &self.payload, 0);
        self.last_lsn = wal.as_mut().map_or(1, append);
        self.last_lsn
    }
}

#[derive(Debug)]
pub enum OpenError {
    Io(io::Error),
    NotInitialized,
    AlreadyInitialized,
    /// Another `Shard` holds the directory.
    InUse,
    Unsupported(String),
    /// The superblock.
    Corrupt(String),
    /// The WAL or a node file is damaged; C++ aborts here (`storage_fatal`).
    Storage(String),
    /// No usable mint lease block, so nothing could be created.
    Lease(String),
    /// The superblock slots' device placement fails, or cannot be read and was not accepted.
    Placement(String),
}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::InvalidData { OpenError::Storage(e.to_string()) } else { OpenError::Io(e) }
    }
}

pub const DEFAULT_SEGMENT_BYTES: u64 = 64 << 20;

/// One shard: the single owner of its objects, its WAL stream and its mint lease.
pub struct Shard {
    id: u16,
    /// How many the space has.
    shards: u16,
    objects: IdMap<Object>,
    tombstones: VecDeque<(ObjectId, u64)>,
    minter: Minter,
    block: Block,
    /// The superblock's; 0 in memory.
    term: u64,
    /// None in memory: what is applied counts as durable at once.
    wal: Option<Writer>,
    admission: Admission,
    stats: Stats,
    torn_tails: u64,
    /// Shared by all the space's shards. After `wal`: dropping that waits for the write in flight.
    _lock: Option<Arc<fs::File>>,
}

/// How a directory is opened, beyond the authority it mints from.
pub struct Config {
    pub segment_bytes: u64,
    /// Accept superblock placement that cannot be read (--sb-placement unchecked).
    pub allow_unchecked: bool,
    /// How long a start waits for an earlier process's I/O on the WAL.
    pub io_fence_wait: Duration,
    /// Accept WAL files without an `io_fence` record: the kernel rebooted since they were written.
    pub io_fence_adopt: bool,
    pub admission: Admission,
}

/// What a shard lets wait for the disk before it answers `Overloaded` (docs/S1_ADMISSION.md). Whatever finds nothing
/// waiting is admitted, so one request may pass a budget.
#[derive(Clone, Copy)]
pub struct Admission {
    /// Record bytes no flush has taken yet.
    pub wal_buffer_bytes: u64,
    /// Answers and tombstones waiting for their record.
    pub waiter_bytes: u64,
}

impl Default for Admission {
    fn default() -> Admission {
        Admission { wal_buffer_bytes: 30 << 20, waiter_bytes: 32 << 20 }
    }
}

/// What one waiter counts for besides its result: C++'s sizeof(Waiter), so both refuse at the same load.
const WAITER: u64 = 256;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Stats {
    pub refused_wal_buffer: u64,
    pub refused_waiter: u64,
    pub waiters: u64,
    pub waiters_peak: u64,
    pub waiter_bytes: u64,
    pub waiter_bytes_peak: u64,
    /// Bytes of the objects' payloads.
    pub payload_bytes: u64,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            segment_bytes: DEFAULT_SEGMENT_BYTES,
            allow_unchecked: false,
            io_fence_wait: Duration::from_secs(120),
            io_fence_adopt: false,
            admission: Admission::default(),
        }
    }
}

/// Creates an empty object space in `dir`, which must be missing or empty (C13).
pub fn init(dir: &Path, leases: &Leases) -> Result<(), OpenError> {
    init_with(dir, leases, false)
}

/// `init`; `allow_unchecked` as in `Config`.
pub fn init_with(dir: &Path, leases: &Leases, allow_unchecked: bool) -> Result<(), OpenError> {
    wal::make_dirs(dir)?;
    let _lock = lock(dir)?;
    create(dir, leases, 1, &Config { allow_unchecked, ..Config::default() }).map(drop)
}

/// The new space holds the block returned. The caller holds the directory's lock.
fn create(dir: &Path, leases: &Leases, shards: u16, cfg: &Config) -> Result<Block, OpenError> {
    let leftover = fs::read_dir(dir)?.next().is_some();
    if leftover && (!matches!(space::read(dir), Ok(None)) || !unfinished_init(dir)?) {
        return Err(OpenError::AlreadyInitialized);
    }
    let mut sb = Superblock::new(space::random_uuid()?);
    let block = leases.take(shards.into(), &sb)?;
    sb.hold(block, shards);
    if leftover {
        space::remove_files(dir);
        let _ = fs::remove_dir(wal::stream_dir(dir, 0));
        let _ = fs::remove_dir(dir.join("wal"));
    }
    node::write_fence(dir, cfg.io_fence_adopt)?;
    node::write_primary(dir)?;
    fs::create_dir(dir.join("wal"))?;
    fs::create_dir(wal::stream_dir(dir, 0))?;
    wal::sync_dir(&dir.join("wal"))?;
    wal::sync_dir(dir)?;
    if let Some(parent) = dir.parent() {
        wal::sync_dir(parent)?;
    }
    let made = space::create_files(dir).map_err(OpenError::Io);
    if let Err(e) = made.and_then(|_| space::require_placement(dir, cfg.allow_unchecked).map_err(OpenError::Placement))
    {
        // Undo only what this attempt made; anything else stays, and a retry then refuses.
        if !matches!(e, OpenError::Io(_)) {
            space::remove_files(dir);
            node::remove(dir);
        }
        let _ = fs::remove_dir(wal::stream_dir(dir, 0));
        let _ = fs::remove_dir(dir.join("wal"));
        return Err(e);
    }
    space::write(dir, &mut sb)?;
    space::write(dir, &mut sb)?; // all four slots hold a copy from init on
    Ok(block)
}

/// One engine per data directory: the C++ engine locks the directory itself too, so they exclude each other.
fn lock(dir: &Path) -> Result<fs::File, OpenError> {
    let d = fs::File::open(dir)?;
    if !d.metadata()?.is_dir() {
        return Err(OpenError::Unsupported(format!("data directory {} is not a directory", dir.display())));
    }
    match d.try_lock() {
        Ok(()) => Ok(d),
        Err(TryLockError::WouldBlock) => Err(OpenError::InUse),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// With no valid superblock copy: whether `dir` holds only what init makes before its first copy, so init
/// never finished and runs again (crash design rule 3). Anything else, a WAL segment above all, is damage.
fn unfinished_init(dir: &Path) -> io::Result<bool> {
    fn only(dir: &Path, allowed: &[&str]) -> io::Result<bool> {
        match fs::read_dir(dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
            Err(e) => Err(e),
            Ok(entries) => {
                for e in entries {
                    let name = e?.file_name();
                    if !allowed.iter().any(|a| name == *a) {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
        }
    }
    // Init makes wal/s000 before either superblock file, so a superblock file without it is not init's.
    let real = |p: &Path| match wal::is_real_dir(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        r => r.map(Some),
    };
    let (wal, stream) = (real(&dir.join("wal"))?, real(&wal::stream_dir(dir, 0))?);
    if wal == Some(false) || stream == Some(false) {
        return Ok(false);
    }
    let made_by_init =
        stream.is_some() || ["superblock.a", "superblock.b"].iter().all(|n| fs::symlink_metadata(dir.join(n)).is_err());
    Ok(made_by_init
        && node::may_become_primary(dir)
        && only(
            dir,
            &["wal", "superblock.a", "superblock.b", "io_fence", "io_fence.tmp", "role", "role.tmp", "lost+found"],
        )?
        && only(&dir.join("wal"), &["s000"])?
        && only(&wal::stream_dir(dir, 0), &[])?)
}

/// What a stream's log says: its objects by the version rule (section 12), and where it ends.
type Recovered = (IdMap<Object>, wal::ScanEnd);

/// `shards`: how many this space is opened with; every object must be in its owner's stream.
fn recover_stream(dir: &Path, uuid: &[u8; 16], stream: u16, shards: Option<u16>) -> Result<Recovered, OpenError> {
    let mut objects = IdMap::default();
    let mut bad = None;
    let end = wal::scan(dir, stream, uuid, |r| {
        if bad.is_none() {
            bad = match shards {
                Some(n) if owner(r.id, n) != stream => Some(other_shards(stream, n)),
                _ => replay(&mut objects, r).err().map(OpenError::Storage),
            };
        }
    })?;
    bad.map_or(Ok((objects, end)), Err)
}

fn other_shards(stream: u16, shards: u16) -> OpenError {
    OpenError::Unsupported(format!(
        "WAL stream s{stream:03} holds objects that belong elsewhere with {shards} shards: start with the number that \
         wrote them (changing it needs checkpoints, a later slice)"
    ))
}

fn superblock(dir: &Path) -> Result<Superblock, OpenError> {
    let sb = match space::read(dir).map_err(OpenError::Corrupt)? {
        Some(sb) => sb,
        None if !unfinished_init(dir)? => {
            if fs::symlink_metadata(dir.join("wal")).is_ok() {
                wal::streams(dir)?; // says more exactly what is wrong
            }
            return Err(OpenError::Corrupt(format!(
                "no valid SNC superblock in {} (data present: refusing to initialize, spec C13)",
                dir.display()
            )));
        }
        None => return Err(OpenError::NotInitialized),
    };
    if sb.active_ckpt != 0 {
        return Err(OpenError::Unsupported(format!("checkpoint {} (checkpoints are a later slice)", sb.active_ckpt)));
    }
    Ok(sb)
}

/// Recovery of the whole space, read only: its objects, and the end of each stream.
#[allow(clippy::type_complexity)]
pub fn recover(dir: &Path) -> Result<(IdMap<Object>, Vec<wal::ScanEnd>, Superblock), OpenError> {
    let sb = superblock(dir)?;
    let mut objects = IdMap::default();
    let mut ends = Vec::new();
    for s in wal::streams(dir)? {
        let (o, end) = recover_stream(dir, &sb.uuid, s, None)?;
        objects.extend(o);
        ends.push(end);
    }
    Ok((objects, ends, sb))
}

/// Recovers every shard's stream on a thread of its own that calls `enter` first: what is allocated there is close to
/// the CPU `enter` pins it to.
fn recover_shards(
    dir: &Path,
    uuid: &[u8; 16],
    shards: u16,
    enter: impl Fn(u16) + Sync,
) -> Result<Vec<Recovered>, OpenError> {
    let found = wal::streams(dir)?;
    if !found.contains(&0) {
        return Err(OpenError::Storage("WAL stream s000 is missing: init makes it before the first superblock".into()));
    }
    let all = thread::scope(|t| {
        let started: Vec<_> = (0..shards)
            .map(|s| {
                let (found, enter) = (&found, &enter);
                t.spawn(move || {
                    enter(s);
                    if !found.contains(&s) {
                        return Ok((IdMap::default(), wal::ScanEnd::empty()));
                    }
                    recover_stream(dir, uuid, s, Some(shards))
                })
            })
            .collect();
        started.into_iter().map(|t| t.join().expect("recovery")).collect::<Result<Vec<_>, _>>()
    })?;
    // Every stream's directory is made before the first record, so one that is missing was lost.
    if all.iter().any(|(_, end)| end.next_lsn > 1)
        && let Some(s) = (0..shards).find(|s| !found.contains(s))
    {
        return Err(OpenError::Unsupported(format!(
            "WAL stream s{s:03} is missing: lost, or this space was written with fewer than {shards} shards (changing \
             that needs checkpoints, a later slice)"
        )));
    }
    for &s in found.iter().filter(|&&s| s >= shards) {
        if recover_stream(dir, uuid, s, None)?.1.next_lsn > 1 {
            return Err(other_shards(s, shards));
        }
    }
    Ok(all)
}

/// The shard that owns `id` in a space of `shards` (include/snc/slot_map.h's default assignment).
pub fn owner(id: ObjectId, shards: u16) -> u16 {
    id.slot() % shards
}

/// Version-gated redo (C11), idempotent in LSN order. A delete forgets the object, so an older
/// record replayed after it would bring it back: out-of-order install (checkpoints) needs more.
pub fn replay(objects: &mut IdMap<Object>, r: &Record) -> Result<(), String> {
    let newer = objects.get(&r.id).is_none_or(|o| o.version < r.version);
    match r.rec_type {
        RecType::Delete => {
            if newer {
                objects.remove(&r.id);
            }
        }
        RecType::Create | RecType::Update => {
            let t = type_desc(r.type_id).ok_or_else(|| format!("LSN {}: unknown type {}", r.lsn, r.type_id))?;
            if r.schema_ver != t.schema_ver || !(t.check)(r.payload) {
                return Err(format!("LSN {}: payload fails type {} check", r.lsn, r.type_id));
            }
            if newer {
                let o = Object {
                    type_id: r.type_id,
                    schema_ver: r.schema_ver,
                    version: r.version,
                    payload: r.payload.to_vec(),
                    last_lsn: r.lsn,
                    deleted: false,
                };
                objects.insert(r.id, o);
            }
        }
    }
    Ok(())
}

impl Shard {
    /// Recovers the space in `dir`, one shard, takes a fresh mint lease block (C12), and starts a new WAL
    /// segment. Nothing is served before this returns.
    pub fn open(dir: &Path, leases: &Leases) -> Result<Shard, OpenError> {
        Self::open_with(dir, leases, &Config::default())
    }

    pub fn open_with(dir: &Path, leases: &Leases, cfg: &Config) -> Result<Shard, OpenError> {
        let mut one = Self::recovered(lock(dir)?, dir, leases, cfg, 1, None, |_| {}, |_| None)?;
        Ok(one.pop().unwrap())
    }

    /// A server's start: opens the space in `dir` as `shards` shards, creating it first if there is none. Either way
    /// it takes one block. `enter` is called on each shard's recovery thread. `notify(s)` is called, on another
    /// thread, whenever a commit of shard `s` made progress that `poll_commit` can take in.
    pub fn start(
        dir: &Path,
        leases: &Leases,
        cfg: &Config,
        shards: u16,
        enter: impl Fn(u16) + Sync,
        notify: impl Fn(u16) -> Notify,
    ) -> Result<Vec<Shard>, OpenError> {
        wal::make_dirs(dir)?;
        let lock = lock(dir)?;
        node::fence_wait(dir, cfg.io_fence_wait, cfg.io_fence_adopt)?; // a damaged record stops a new directory too
        let block = match create(dir, leases, shards, cfg) {
            Err(OpenError::AlreadyInitialized) => None,
            r => Some(r?),
        };
        Self::recovered(lock, dir, leases, cfg, shards, block, enter, |s| Some(notify(s)))
    }

    /// `block`: the one a space just created holds, else a fresh one is taken.
    #[allow(clippy::too_many_arguments)]
    fn recovered(
        lock: fs::File,
        dir: &Path,
        leases: &Leases,
        cfg: &Config,
        shards: u16,
        block: Option<Block>,
        enter: impl Fn(u16) + Sync,
        notify: impl Fn(u16) -> Option<Notify>,
    ) -> Result<Vec<Shard>, OpenError> {
        if let Some(what) = space::foreign_state(dir).map_err(OpenError::Corrupt)? {
            return Err(OpenError::Unsupported(format!("{what} written by another engine or a later build")));
        }
        let fenced = node::fence_wait(dir, cfg.io_fence_wait, cfg.io_fence_adopt)?; // before anything else is judged, as in C++
        if let Some(sb) = space::read(dir).map_err(OpenError::Corrupt)? {
            if sb.term == u64::MAX {
                return Err(OpenError::Corrupt("the superblock's term is not a valid one".into()));
            }
            wal::streams(dir)?;
            if sb.lease_hi == 0 && (2..=FIRST_BLOCK_LEASE).contains(&sb.next_lease) {
                return Err(OpenError::Lease(
                    "this data directory minted IDs from its own counter (no lease blocks), so it never joins a \
                     lease authority, a replicated pair or a cluster (AD-1): start a new directory with lease blocks"
                        .into(),
                ));
            }
            if !node::is_primary(dir) {
                return Err(OpenError::Unsupported(
                    "this data directory may hold a standby's records and never verified its lease authority with a \
                     primary: it does not start as a primary"
                        .into(),
                ));
            }
            if sb.lease_hi == 0 || sb.lease_authority == 0 {
                return Err(OpenError::Lease(
                    "this data directory has no lease authority on record but held a lease block (N2): it never \
                     adopts one; reseed it from a verified peer"
                        .into(),
                ));
            }
        }
        let mut sb = superblock(dir)?;
        let history = node::read_history(dir)?;
        let recovered = recover_shards(dir, &sb.uuid, shards, enter)?;
        if block.is_none() {
            space::require_placement(dir, cfg.allow_unchecked).map_err(OpenError::Placement)?; // else by create
        }
        let fresh = block.is_some();
        let block = block.map_or_else(|| leases.take(shards.into(), &sb), Ok)?;
        if recovered.iter().any(|(_, end)| end.max_lease >= block.lo) {
            return Err(OpenError::Lease("an ID in this directory is in the fresh lease block".into()));
        }
        if !fenced {
            node::write_fence(dir, cfg.io_fence_adopt)?;
        }
        wal::streams(dir)?.into_iter().for_each(|s| wal::sync_segments(dir, s));
        let ends: Vec<_> = recovered.iter().map(|(_, end)| (end.hole, end.next_lsn)).collect();
        node::open_history(dir, history, fresh, &ends)?;
        sb.hold(block, shards);
        space::restore(dir)?;
        space::write(dir, &mut sb)?;
        for s in 0..shards {
            fs::create_dir_all(wal::stream_dir(dir, s))?;
        }
        wal::sync_dir(&dir.join("wal"))?;
        let lock = Arc::new(lock);
        let shard = |(s, (objects, end)): (u16, Recovered)| {
            let payload_bytes = objects.values().map(|o: &Object| o.payload.len() as u64).sum();
            Ok(Shard {
                id: s,
                shards,
                objects,
                tombstones: VecDeque::new(),
                minter: Minter::new(block.lo + u64::from(s)),
                block,
                term: sb.term,
                wal: Some(Writer::open(dir, s, sb.uuid, end.next_lsn, cfg.segment_bytes, notify(s))?),
                admission: cfg.admission,
                stats: Stats { payload_bytes, ..Stats::default() },
                torn_tails: end.torn_tails,
                _lock: Some(lock.clone()),
            })
        };
        (0..).zip(recovered).map(shard).collect()
    }

    /// Shards that keep nothing on disk. Each start takes a fresh block, so an ID from an earlier one is not found.
    pub fn in_memory(leases: &Leases, shards: u16) -> Result<Vec<Shard>, OpenError> {
        let block = leases.take(shards.into(), &Superblock::new([0; 16]))?;
        let shard = |id: u16| Shard {
            id,
            shards,
            objects: IdMap::default(),
            tombstones: VecDeque::new(),
            minter: Minter::new(block.lo + u64::from(id)),
            block,
            term: 0,
            wal: None,
            admission: Admission::default(), // nothing ever waits
            stats: Stats::default(),
            torn_tails: 0,
            _lock: None,
        };
        Ok((0..shards).map(shard).collect())
    }

    /// 0 in memory.
    pub fn durable_lsn(&self) -> u64 {
        self.wal.as_ref().map_or(0, Writer::durable_lsn)
    }

    fn durable(&self, lsn: u64) -> bool {
        self.wal.as_ref().is_none_or(|w| lsn <= w.durable_lsn())
    }

    pub fn term(&self) -> u64 {
        self.term
    }

    /// The leases this shard mints from, [lo, hi).
    pub fn lease_block(&self) -> (u64, u64) {
        (self.block.lo, self.block.hi)
    }

    /// All zero in memory.
    pub fn space_uuid(&self) -> [u8; 16] {
        self.wal.as_ref().map_or([0; 16], Writer::uuid)
    }

    /// False when the filesystem refused O_DIRECT (outside the durability contract).
    pub fn direct_io(&self) -> bool {
        self.wal.as_ref().is_some_and(Writer::direct)
    }

    pub fn torn_tails(&self) -> u64 {
        self.torn_tails
    }

    /// Live objects (tombstones excluded), for checks and tests.
    pub fn objects(&self) -> impl Iterator<Item = (&ObjectId, &Object)> {
        self.objects.iter().filter(|(_, o)| !o.deleted)
    }

    /// Every record logged so far becomes durable before this returns.
    pub fn commit(&mut self) -> u64 {
        if let Some(w) = &mut self.wal {
            w.flush();
        }
        self.drop_tombstones();
        self.durable_lsn()
    }

    /// Group commit without waiting: takes in the flush that finished and starts the next when it is due, once the
    /// oldest record is `group` old.
    pub fn poll_commit(&mut self, group: Duration) {
        if let Some(w) = &mut self.wal {
            w.poll(group);
        }
        self.drop_tombstones();
    }

    /// `poll_commit` has a flush to start, and `notify` will not say when.
    pub fn gathering(&self) -> bool {
        self.wal.as_ref().is_some_and(Writer::gathering)
    }

    /// Drops the tombstones whose delete is durable.
    fn drop_tombstones(&mut self) {
        while let Some(&(id, lsn)) = self.tombstones.front()
            && self.durable(lsn)
        {
            self.objects.remove(&id);
            self.tombstones.pop_front();
            self.unhold(WAITER);
        }
    }

    /// The reply, once it may be sent. Until then it counts as waiting, so keep what comes back.
    pub fn ready(&mut self, mut p: Pending) -> Result<Reply, Pending> {
        let cost = WAITER + p.reply.result.len() as u64;
        if !self.durable(p.wait_lsn) {
            if !p.held {
                p.held = true;
                self.hold(cost);
            }
            return Err(p);
        }
        if p.held {
            self.unhold(cost);
        }
        let mut r = p.reply;
        r.durable |= p.wait_lsn != 0;
        Ok(r)
    }

    pub fn wait(&mut self, p: Pending) -> Reply {
        if !self.durable(p.wait_lsn) {
            self.commit();
        }
        self.ready(p).unwrap_or_else(|_| unreachable!("commit makes every logged record durable"))
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Memory the objects take.
    pub fn heap_live(&self) -> u64 {
        self.stats.payload_bytes + (self.objects.len() * size_of::<(ObjectId, Object)>()) as u64
    }

    /// None in memory.
    pub fn wal(&self) -> Option<&Writer> {
        self.wal.as_ref()
    }

    fn hold(&mut self, bytes: u64) {
        self.stats.waiters += 1;
        self.stats.waiter_bytes += bytes;
        self.stats.waiters_peak = self.stats.waiters_peak.max(self.stats.waiters);
        self.stats.waiter_bytes_peak = self.stats.waiter_bytes_peak.max(self.stats.waiter_bytes);
    }

    fn unhold(&mut self, bytes: u64) {
        self.stats.waiters -= 1;
        self.stats.waiter_bytes -= bytes;
    }

    /// Whether a request that may log `wal` bytes and hold back `waiter` bytes may run. Asked before it changes
    /// anything, and before the lookup, so a refusal tells nothing about the object (M-U7).
    fn admit(&mut self, wal: usize, waiter: u64) -> bool {
        let Some(w) = &self.wal else { return true };
        let active = w.active_bytes() as u64;
        if wal != 0 && active != 0 && active + wal as u64 > self.admission.wal_buffer_bytes {
            self.stats.refused_wal_buffer += 1;
            return false;
        }
        if waiter != 0 && self.stats.waiters != 0 && self.stats.waiter_bytes + waiter > self.admission.waiter_bytes {
            self.stats.refused_waiter += 1;
            return false;
        }
        true
    }

    fn reply(&self, status: Status, id: ObjectId, version: u64, wait_lsn: u64) -> Pending {
        Pending {
            reply: Reply { status, app_code: 0, version, durable: false, id, result: Vec::new() },
            wait_lsn,
            held: false,
        }
    }

    /// `p` carries `BadArgs`; an application rejection turns it into `App`.
    fn rejected(rej: Reject, mut p: Pending) -> Pending {
        if let Reject::App(code) = rej {
            p.reply.status = Status::App;
            p.reply.app_code = code;
        }
        p
    }

    /// A reply produced after the lookup reveals what the lookup saw, so by default it waits for the
    /// object's last write whatever its status (R-U7-1); `lazy` requests answer at once (R-U7-5).
    fn observed(&self, status: Status, id: ObjectId, version: u64, lsn: u64, lazy: bool) -> Pending {
        let mut p = self.reply(status, id, version, if lazy { 0 } else { lsn });
        p.reply.durable = lsn != 0 && self.durable(lsn);
        p
    }

    /// Loads the objects into the cache: together, as each is a miss of its own when it is run.
    pub fn prefetch(&self, ids: impl Iterator<Item = ObjectId> + Clone) {
        for id in ids.clone() {
            black_box(self.objects.contains_key(&id));
        }
        for id in ids {
            black_box(self.objects.get(&id).and_then(|o| o.payload.first().copied()));
        }
    }

    /// Missing, or a tombstone: E_NOT_FOUND, by default only once the delete is durable.
    fn not_found(&self, id: ObjectId, lazy: bool) -> Pending {
        let lsn = self.objects.get(&id).map_or(0, |o| o.last_lsn);
        self.observed(Status::NotFound, id, 0, lsn, lazy)
    }

    pub fn owner(&self, id: ObjectId) -> u16 {
        owner(id, self.shards)
    }

    pub fn owns(&self, id: ObjectId) -> bool {
        self.owner(id) == self.id
    }

    /// An ID no object ever had. The entry shard mints, and skips the ones it does not `want` (spec section 1).
    pub fn mint(&mut self, want: impl Fn(&Shard, ObjectId) -> bool) -> ObjectId {
        loop {
            let id = self.minter.next();
            if want(self, id) {
                return id;
            }
        }
    }

    pub fn create(&mut self, type_id: u32, args: &[u8]) -> Pending {
        let id = self.mint(Shard::owns);
        self.create_as(id, type_id, args)
    }

    /// `id`: fresh from a shard's `mint`, and owned by this one. A refused create uses it up but answers the null
    /// ID: an ID no client saw need not be remembered (AFR-R-34, M1).
    pub fn create_as(&mut self, id: ObjectId, type_id: u32, args: &[u8]) -> Pending {
        let Some(t) = type_desc(type_id) else {
            return self.reply(Status::TypeMismatch, ObjectId::NULL, 0, 0);
        };
        let op = t.op(t.create_op).expect("type registers its create op");
        let Apply::Create(apply) = op.apply else { unreachable!("create_op is a create") };
        if args.len() > op.max_args {
            return self.reply(Status::BadArgs, ObjectId::NULL, 0, 0);
        }
        if !self.admit(wal::record_size(t.max_size), WAITER + op.max_result as u64) {
            return self.reply(Status::Overloaded, ObjectId::NULL, 0, 0);
        }
        let mut payload = vec![0u8; t.initial_size];
        if let Err(rej) = (op.validate)(&payload, args) {
            return Self::rejected(rej, self.reply(Status::BadArgs, ObjectId::NULL, 0, 0));
        }
        apply(&mut payload, args);
        self.stats.payload_bytes += payload.len() as u64;
        let mut o = Object { type_id, schema_ver: t.schema_ver, version: 1, payload, last_lsn: 0, deleted: false };
        let lsn = o.log(&mut self.wal, RecType::Create, id);
        assert!(self.objects.insert(id, o).is_none(), "ObjectID minted twice: {id}");
        self.reply(Status::Ok, id, 1, lsn)
    }

    pub fn execute(&mut self, id: ObjectId, op_id: u32, args: &[u8], opts: ExecOptions) -> Pending {
        let desc = op_desc(op_id);
        if let Some((_, OpDesc { apply: Apply::Read(_), .. })) = desc {
            let p = self.run(id, desc, args, opts, opts.allow_undurable);
            // It changed nothing, so it can still be refused.
            let waits = !self.durable(p.wait_lsn);
            if waits && !self.admit(0, WAITER + p.reply.result.len() as u64) {
                return self.reply(Status::Overloaded, id, 0, 0);
            }
            return p;
        }
        let mutation = desc.filter(|(_, op)| matches!(op.apply, Apply::Mutate(_)));
        let lazy = opts.allow_undurable || (mutation.is_some() && opts.durability == Durability::Applied);
        let (wal, waiter) = match mutation {
            // Its own record and that of a second object of this shard, which a transfer writes too.
            Some((t, op)) => {
                let waits = opts.durability == Durability::Durable;
                let waiter = if waits { WAITER + op.max_result as u64 } else { 0 };
                (wal::record_size(t.max_size) + largest_record(), waiter)
            }
            None => (0, if lazy { 0 } else { WAITER }),
        };
        if !self.admit(wal, waiter) {
            return self.reply(Status::Overloaded, id, 0, 0);
        }
        self.run(id, desc, args, opts, lazy)
    }

    fn run(
        &mut self,
        id: ObjectId,
        desc: Option<(&'static TypeDesc, &'static OpDesc)>,
        args: &[u8],
        opts: ExecOptions,
        lazy: bool,
    ) -> Pending {
        let Some(obj) = self.objects.get_mut(&id).filter(|o| !o.deleted) else {
            return self.not_found(id, lazy);
        };
        let (lsn, version) = (obj.last_lsn, obj.version);
        let (t, op) = match desc {
            Some((t, op)) if matches!(op.apply, Apply::Read(_) | Apply::Mutate(_)) => (t, op),
            _ => return self.observed(Status::UnknownOp, id, 0, lsn, lazy),
        };
        if t.type_id != obj.type_id {
            return self.observed(Status::TypeMismatch, id, 0, lsn, lazy);
        }
        if args.len() > op.max_args {
            return self.observed(Status::BadArgs, id, 0, lsn, lazy);
        }
        if opts.expected_version != 0 && opts.expected_version != version {
            return self.observed(Status::VersionConflict, id, version, lsn, lazy);
        }
        if let Err(rej) = (op.validate)(&obj.payload, args) {
            return Self::rejected(rej, self.observed(Status::BadArgs, id, version, lsn, lazy));
        }
        let mut result = Vec::new();
        let wait = match op.apply {
            Apply::Read(read) => {
                read(&obj.payload, args, &mut result);
                if opts.allow_undurable { 0 } else { lsn }
            }
            Apply::Mutate(apply) => {
                apply(&mut obj.payload, args, &mut result);
                debug_assert!((t.check)(&obj.payload));
                obj.version += 1;
                let lsn = obj.log(&mut self.wal, RecType::Update, id);
                if opts.durability == Durability::Durable { lsn } else { 0 }
            }
            Apply::Create(_) | Apply::Delete => unreachable!(),
        };
        if result.len() > op.max_result {
            eprintln!("snc: handler contract violated: result larger than max_result (op {})", op.name);
            std::process::abort();
        }
        let (version, lsn) = (obj.version, obj.last_lsn);
        let mut p = self.reply(Status::Ok, id, version, wait);
        p.reply.durable = self.durable(lsn);
        p.reply.result = result;
        p
    }

    pub fn delete(&mut self, id: ObjectId, opts: ExecOptions) -> Pending {
        let lazy = opts.allow_undurable || opts.durability == Durability::Applied;
        // The tombstone waits, and the answer unless it is to come at once.
        let waiters = if opts.durability == Durability::Durable { 2 } else { 1 };
        if !self.admit(wal::record_size(0), waiters * WAITER) {
            return self.reply(Status::Overloaded, id, 0, 0);
        }
        let Some(obj) = self.objects.get(&id).filter(|o| !o.deleted) else {
            return self.not_found(id, lazy);
        };
        if opts.expected_version != 0 && opts.expected_version != obj.version {
            return self.observed(Status::VersionConflict, id, obj.version, obj.last_lsn, lazy);
        }
        let t = type_desc(obj.type_id).expect("objects have registered types");
        if let Some(op) = t.delete_op.and_then(|d| t.op(d))
            && let Err(rej) = (op.validate)(&obj.payload, &[])
        {
            return Self::rejected(rej, self.observed(Status::BadArgs, id, obj.version, obj.last_lsn, lazy));
        }
        let obj = self.objects.get_mut(&id).unwrap();
        obj.version += 1;
        obj.deleted = true;
        self.stats.payload_bytes -= std::mem::take(&mut obj.payload).len() as u64;
        let version = obj.version;
        let lsn = obj.log(&mut self.wal, RecType::Delete, id);
        if self.durable(lsn) {
            self.objects.remove(&id); // in memory
        } else {
            self.tombstones.push_back((id, lsn));
            self.hold(WAITER);
        }
        let wait = if opts.durability == Durability::Durable { lsn } else { 0 };
        let mut p = self.reply(Status::Ok, id, version, wait);
        p.reply.durable = self.durable(lsn);
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::{TestDir, leases};

    /// AD-1 and N2: IDs from a local counter, or from a block of an unknown authority, end the directory's use.
    #[test]
    fn a_directory_without_a_known_authority_is_refused_untouched() {
        for (next_lease, lease_hi) in [(1, 0), (2, 0), (1 << 32, 0), (1 << 33, 1 << 34)] {
            let d = TestDir::new("counter");
            init(d.path(), &leases()).unwrap();
            let mut sb = space::read(d.path()).unwrap().unwrap();
            (sb.next_lease, sb.lease_lo, sb.lease_hi, sb.lease_authority) = (next_lease, 0, lease_hi, 0);
            space::write(d.path(), &mut sb).unwrap();
            assert!(matches!(Shard::open(d.path(), &leases()), Err(OpenError::Lease(_))));
            assert_eq!(space::read(d.path()), Ok(Some(sb)));
        }
    }

    #[test]
    #[should_panic(expected = "ObjectID minted twice")]
    fn an_id_given_out_twice_ends_the_shard() {
        let d = TestDir::new("twice");
        init(d.path(), &leases()).unwrap();
        let mut s = Shard::open(d.path(), &leases()).unwrap();
        let args = crate::account::create_args(0, 1, b"", b"");
        let id = s.mint(Shard::owns);
        for _ in 0..2 {
            let _ = s.create_as(id, crate::account::TYPE_ID, &args);
        }
    }
}
