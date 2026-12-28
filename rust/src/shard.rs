use std::collections::{HashMap, VecDeque};
use std::fs::{self, TryLockError};
use std::io;
use std::path::Path;
use std::time::Duration;

use crate::id::{Minter, ObjectId};
use crate::lease::{Block, Leases};
use crate::node;
use crate::space::{self, Superblock};
use crate::types::{Apply, OpDesc, Reject, Status, TypeDesc, op_desc, type_desc};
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

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Object {
    pub type_id: u32,
    pub schema_ver: u16,
    pub version: u64,
    pub payload: Vec<u8>,
    last_lsn: u64,
    deleted: bool,
}

#[derive(Debug)]
pub enum OpenError {
    Io(io::Error),
    NotInitialized,
    AlreadyInitialized,
    /// Another `Shard` holds the directory.
    InUse,
    Unsupported(String),
    Corrupt(String),
    /// No usable mint lease block, so nothing could be created.
    Lease(String),
    /// The superblock slots' device placement fails, or cannot be read and was not accepted.
    Placement(String),
}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        OpenError::Io(e)
    }
}

pub const DEFAULT_SEGMENT_BYTES: u64 = 64 << 20;

/// One shard: the single owner of its objects, its WAL stream and its mint lease.
pub struct Shard {
    objects: HashMap<ObjectId, Object>,
    tombstones: VecDeque<(ObjectId, u64)>,
    minter: Minter,
    block: Block,
    wal: Writer,
    admission: Admission,
    stats: Stats,
    torn_tails: u64,
    /// After `wal`: dropping that waits for the write in flight.
    _lock: fs::File,
}

/// How a directory is opened, beyond the authority it mints from.
pub struct Config {
    pub segment_bytes: u64,
    /// Accept superblock placement that cannot be read (--sb-placement unchecked).
    pub allow_unchecked: bool,
    /// How long a start waits for an earlier process's I/O on the WAL.
    pub io_fence_wait: Duration,
    pub admission: Admission,
}

/// What a shard lets wait for the disk before it answers `Overloaded` (docs/S1_ADMISSION.md). Whatever finds nothing
/// waiting is admitted, so one request may pass a budget.
#[derive(Clone, Copy)]
pub struct Admission {
    /// Answers and tombstones waiting for their record.
    pub waiter_bytes: u64,
}

impl Default for Admission {
    fn default() -> Admission {
        Admission { waiter_bytes: 32 << 20 }
    }
}

/// What one waiter counts for besides its result: C++'s sizeof(Waiter), so both refuse at the same load.
const WAITER: u64 = 256;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Stats {
    pub refused_waiter: u64,
    pub waiters: u64,
    pub waiter_bytes: u64,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            segment_bytes: DEFAULT_SEGMENT_BYTES,
            allow_unchecked: false,
            io_fence_wait: Duration::from_secs(120),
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
    create(dir, leases, allow_unchecked).map(drop)
}

/// The new space holds the block returned. The caller holds the directory's lock.
fn create(dir: &Path, leases: &Leases, allow_unchecked: bool) -> Result<Block, OpenError> {
    let leftover = fs::read_dir(dir)?.next().is_some();
    if leftover && (!matches!(space::read(dir), Ok(None)) || !unfinished_init(dir)?) {
        return Err(OpenError::AlreadyInitialized);
    }
    let mut sb = Superblock::new(space::random_uuid()?);
    let block = leases.take(1, &sb)?;
    sb.hold(block);
    if leftover {
        space::remove_files(dir);
        let _ = fs::remove_dir(wal::stream_dir(dir));
        let _ = fs::remove_dir(dir.join("wal"));
    }
    node::write_fence(dir)?;
    node::write_primary(dir)?;
    fs::create_dir(dir.join("wal"))?;
    fs::create_dir(wal::stream_dir(dir))?;
    wal::sync_dir(&dir.join("wal"))?;
    wal::sync_dir(dir)?;
    if let Some(parent) = dir.parent() {
        wal::sync_dir(parent)?;
    }
    let made = space::create_files(dir).map_err(OpenError::Io);
    if let Err(e) = made.and_then(|_| space::require_placement(dir, allow_unchecked).map_err(OpenError::Placement)) {
        // Undo only what this attempt made; anything else stays, and a retry then refuses.
        if !matches!(e, OpenError::Io(_)) {
            space::remove_files(dir);
            node::remove(dir);
        }
        let _ = fs::remove_dir(wal::stream_dir(dir));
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
    let (wal, stream) = (real(&dir.join("wal"))?, real(&wal::stream_dir(dir))?);
    if wal == Some(false) || stream == Some(false) {
        return Ok(false);
    }
    let made_by_init =
        stream.is_some() || ["superblock.a", "superblock.b"].iter().all(|n| fs::symlink_metadata(dir.join(n)).is_err());
    Ok(made_by_init
        && node::may_become_primary(dir)?
        && only(dir, &["wal", "superblock.a", "superblock.b", "io_fence", "io_fence.tmp", "role", "role.tmp"])?
        && only(&dir.join("wal"), &["s000"])?
        && only(&wal::stream_dir(dir), &[])?)
}

/// Recovery, read only: the objects the space's WAL holds, by the version rule (section 12).
pub fn recover(dir: &Path) -> Result<(HashMap<ObjectId, Object>, wal::ScanEnd, Superblock), OpenError> {
    let sb = match space::read(dir).map_err(OpenError::Corrupt)? {
        Some(sb) => sb,
        None if !unfinished_init(dir)? => return Err(OpenError::Corrupt("no valid superblock copy".into())),
        None => return Err(OpenError::NotInitialized),
    };
    if sb.active_ckpt != 0 {
        return Err(OpenError::Unsupported(format!("checkpoint {} (checkpoints are a later slice)", sb.active_ckpt)));
    }
    let mut objects = HashMap::new();
    let mut bad = None;
    let end = wal::scan(dir, &sb.uuid, |r| {
        if bad.is_none() {
            bad = replay(&mut objects, r).err();
        }
    })?;
    if let Some(b) = bad {
        return Err(OpenError::Corrupt(b));
    }
    Ok((objects, end, sb))
}

/// Version-gated redo (C11), idempotent in LSN order. A delete forgets the object, so an older
/// record replayed after it would bring it back: out-of-order install (checkpoints) needs more.
pub fn replay(objects: &mut HashMap<ObjectId, Object>, r: &Record) -> Result<(), String> {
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
    /// Recovers the space in `dir`, takes a fresh mint lease block (C12), and starts a new WAL
    /// segment. Nothing is served before this returns.
    pub fn open(dir: &Path, leases: &Leases) -> Result<Shard, OpenError> {
        Self::open_with(dir, leases, &Config::default())
    }

    pub fn open_with(dir: &Path, leases: &Leases, cfg: &Config) -> Result<Shard, OpenError> {
        Self::recovered(lock(dir)?, dir, leases, cfg, None, None)
    }

    /// A server's start: opens the space in `dir`, creating it first if there is none. Either way it takes one block.
    /// `notify` is called, on another thread, whenever a commit made progress that `poll_commit` can take in.
    pub fn start(dir: &Path, leases: &Leases, cfg: &Config, notify: Notify) -> Result<Shard, OpenError> {
        wal::make_dirs(dir)?;
        let lock = lock(dir)?;
        let block = match create(dir, leases, cfg.allow_unchecked) {
            Err(OpenError::AlreadyInitialized) => None,
            r => Some(r?),
        };
        Self::recovered(lock, dir, leases, cfg, block, Some(notify))
    }

    /// `block`: the one a space just created holds, else a fresh one is taken.
    fn recovered(
        lock: fs::File,
        dir: &Path,
        leases: &Leases,
        cfg: &Config,
        block: Option<Block>,
        notify: Option<Notify>,
    ) -> Result<Shard, OpenError> {
        if let Some(what) = space::foreign_state(dir).map_err(OpenError::Corrupt)? {
            return Err(OpenError::Unsupported(format!("{what} written by another engine or a later build")));
        }
        let mut fenced = true;
        if let Some(sb) = space::read(dir).map_err(OpenError::Corrupt)? {
            if sb.lease_hi == 0 || sb.lease_authority == 0 {
                return Err(OpenError::Lease(
                    "this directory holds no lease block of a known authority, so its IDs may repeat another's \
                     (AD-1, N2): start a new directory"
                        .into(),
                ));
            }
            if !node::is_primary(dir)? {
                return Err(OpenError::Unsupported("role is not \"primary\": the records may be incomplete".into()));
            }
            fenced = node::fence_wait(dir, cfg.io_fence_wait)?;
        }
        let (objects, end, mut sb) = recover(dir)?;
        space::require_placement(dir, cfg.allow_unchecked).map_err(OpenError::Placement)?;
        let block = block.map_or_else(|| leases.take(1, &sb), Ok)?;
        if end.max_lease >= block.lo {
            return Err(OpenError::Lease("an ID in this directory is in the fresh lease block".into()));
        }
        if !fenced {
            node::write_fence(dir)?;
        }
        wal::sync_segments(dir);
        sb.hold(block);
        space::restore(dir)?;
        space::write(dir, &mut sb)?;
        let wal = Writer::open(dir, sb.uuid, end.next_lsn, cfg.segment_bytes, notify)?;
        Ok(Shard {
            objects,
            tombstones: VecDeque::new(),
            minter: Minter::new(block.lo),
            block,
            wal,
            admission: cfg.admission,
            stats: Stats::default(),
            torn_tails: end.torn_tails,
            _lock: lock,
        })
    }

    pub fn durable_lsn(&self) -> u64 {
        self.wal.durable_lsn()
    }

    /// The leases this shard mints from, [lo, hi).
    pub fn lease_block(&self) -> (u64, u64) {
        (self.block.lo, self.block.hi)
    }

    pub fn space_uuid(&self) -> [u8; 16] {
        self.wal.uuid()
    }

    /// False when the filesystem refused O_DIRECT (outside the durability contract).
    pub fn direct_io(&self) -> bool {
        self.wal.direct()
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
        self.wal.flush();
        self.drop_tombstones();
        self.wal.durable_lsn()
    }

    /// Group commit without waiting: takes in the flush that finished and starts the next when it is due, once the
    /// oldest record is `group` old.
    pub fn poll_commit(&mut self, group: Duration) {
        self.wal.poll(group);
        self.drop_tombstones();
    }

    /// `poll_commit` has a flush to start, and `notify` will not say when.
    pub fn gathering(&self) -> bool {
        self.wal.gathering()
    }

    /// Drops the tombstones whose delete is durable.
    fn drop_tombstones(&mut self) {
        while let Some(&(id, lsn)) = self.tombstones.front()
            && lsn <= self.wal.durable_lsn()
        {
            self.objects.remove(&id);
            self.tombstones.pop_front();
            self.unhold(WAITER);
        }
    }

    /// The reply, once it may be sent. Until then it counts as waiting, so keep what comes back.
    pub fn ready(&mut self, mut p: Pending) -> Result<Reply, Pending> {
        let cost = WAITER + p.reply.result.len() as u64;
        if p.wait_lsn > self.wal.durable_lsn() {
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
        if p.wait_lsn > self.wal.durable_lsn() {
            self.commit();
        }
        self.ready(p).unwrap_or_else(|_| unreachable!("commit makes every logged record durable"))
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    fn hold(&mut self, bytes: u64) {
        self.stats.waiters += 1;
        self.stats.waiter_bytes += bytes;
    }

    fn unhold(&mut self, bytes: u64) {
        self.stats.waiters -= 1;
        self.stats.waiter_bytes -= bytes;
    }

    /// Whether a request that may hold back `waiter` bytes may run. Asked before it changes anything, and before the
    /// lookup, so a refusal tells nothing about the object (M-U7).
    fn admit(&mut self, waiter: u64) -> bool {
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
        p.reply.durable = lsn != 0 && lsn <= self.wal.durable_lsn();
        p
    }

    /// Missing, or a tombstone: E_NOT_FOUND, by default only once the delete is durable.
    fn not_found(&self, id: ObjectId, lazy: bool) -> Pending {
        let lsn = self.objects.get(&id).map_or(0, |o| o.last_lsn);
        self.observed(Status::NotFound, id, 0, lsn, lazy)
    }

    fn log(&mut self, rec_type: RecType, id: ObjectId) -> u64 {
        let o = &self.objects[&id];
        let payload: &[u8] = if rec_type == RecType::Delete { &[] } else { &o.payload };
        let lsn = self.wal.append(rec_type, o.type_id, id, o.version, o.schema_ver, payload);
        self.objects.get_mut(&id).unwrap().last_lsn = lsn;
        lsn
    }

    /// The ID is minted first, as on the entry shard (spec section 1). A refused create uses it up
    /// but answers the null ID: an ID no client saw need not be remembered (AFR-R-34, M1).
    pub fn create(&mut self, type_id: u32, args: &[u8]) -> Pending {
        let id = self.minter.next();
        let Some(t) = type_desc(type_id) else {
            return self.reply(Status::TypeMismatch, ObjectId::NULL, 0, 0);
        };
        let op = t.op(t.create_op).expect("type registers its create op");
        let Apply::Create(apply) = op.apply else { unreachable!("create_op is a create") };
        if args.len() > op.max_args {
            return self.reply(Status::BadArgs, ObjectId::NULL, 0, 0);
        }
        if !self.admit(WAITER + op.max_result as u64) {
            return self.reply(Status::Overloaded, ObjectId::NULL, 0, 0);
        }
        let mut payload = vec![0u8; t.initial_size];
        if let Err(rej) = (op.validate)(&payload, args) {
            return Self::rejected(rej, self.reply(Status::BadArgs, ObjectId::NULL, 0, 0));
        }
        apply(&mut payload, args);
        let o = Object { type_id, schema_ver: t.schema_ver, version: 1, payload, last_lsn: 0, deleted: false };
        assert!(self.objects.insert(id, o).is_none(), "ObjectID minted twice: {id}");
        let lsn = self.log(RecType::Create, id);
        self.reply(Status::Ok, id, 1, lsn)
    }

    pub fn execute(&mut self, id: ObjectId, op_id: u32, args: &[u8], opts: ExecOptions) -> Pending {
        let desc = op_desc(op_id);
        if let Some((_, OpDesc { apply: Apply::Read(_), .. })) = desc {
            let p = self.run(id, desc, args, opts, opts.allow_undurable);
            // It changed nothing, so it can still be refused.
            let waits = p.wait_lsn > self.wal.durable_lsn();
            if waits && !self.admit(WAITER + p.reply.result.len() as u64) {
                return self.reply(Status::Overloaded, id, 0, 0);
            }
            return p;
        }
        let mutation = desc.filter(|(_, op)| matches!(op.apply, Apply::Mutate(_)));
        let lazy = opts.allow_undurable || (mutation.is_some() && opts.durability == Durability::Applied);
        let waiter = match mutation {
            Some((_, op)) if opts.durability == Durability::Durable => WAITER + op.max_result as u64,
            None if !lazy => WAITER,
            _ => 0,
        };
        if !self.admit(waiter) {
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
        let Some(obj) = self.objects.get(&id).filter(|o| !o.deleted) else {
            return self.not_found(id, lazy);
        };
        let lsn = obj.last_lsn;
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
        if opts.expected_version != 0 && opts.expected_version != obj.version {
            return self.observed(Status::VersionConflict, id, obj.version, lsn, lazy);
        }
        if let Err(rej) = (op.validate)(&obj.payload, args) {
            return Self::rejected(rej, self.observed(Status::BadArgs, id, obj.version, lsn, lazy));
        }
        let mut result = Vec::new();
        let obj = self.objects.get_mut(&id).unwrap();
        let wait = match op.apply {
            Apply::Read(read) => {
                read(&obj.payload, args, &mut result);
                if opts.allow_undurable { 0 } else { obj.last_lsn }
            }
            Apply::Mutate(apply) => {
                apply(&mut obj.payload, args, &mut result);
                debug_assert!((t.check)(&obj.payload));
                obj.version += 1;
                let lsn = self.log(RecType::Update, id);
                if opts.durability == Durability::Durable { lsn } else { 0 }
            }
            Apply::Create(_) | Apply::Delete => unreachable!(),
        };
        let o = &self.objects[&id];
        debug_assert!(result.len() <= op.max_result);
        let mut p = self.reply(Status::Ok, id, o.version, wait);
        p.reply.durable = o.last_lsn <= self.wal.durable_lsn();
        p.reply.result = result;
        p
    }

    pub fn delete(&mut self, id: ObjectId, opts: ExecOptions) -> Pending {
        let lazy = opts.allow_undurable || opts.durability == Durability::Applied;
        // The tombstone waits, and the answer unless it is to come at once.
        let waiters = if opts.durability == Durability::Durable { 2 } else { 1 };
        if !self.admit(waiters * WAITER) {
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
        obj.payload = Vec::new();
        let version = obj.version;
        let lsn = self.log(RecType::Delete, id);
        self.tombstones.push_back((id, lsn));
        self.hold(WAITER);
        let wait = if opts.durability == Durability::Durable { lsn } else { 0 };
        self.reply(Status::Ok, id, version, wait)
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
}
