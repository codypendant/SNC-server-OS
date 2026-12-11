use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use crate::id::{Minter, ObjectId};
use crate::space::{self, Superblock};
use crate::types::{Apply, Reject, Status, op_desc, type_desc};
use crate::wal::{self, Corrupt, RecType, Record, Writer};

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
    /// Reads: answer without waiting for the object's last write to be durable.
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
}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        OpenError::Io(e)
    }
}

impl From<Corrupt> for OpenError {
    fn from(c: Corrupt) -> Self {
        OpenError::Corrupt(c.0)
    }
}

pub const DEFAULT_SEGMENT_BYTES: u64 = 64 << 20;

/// One shard: the single owner of its objects, its WAL stream and its mint lease.
pub struct Shard {
    _lock: fs::File,
    objects: HashMap<ObjectId, Object>,
    tombstones: Vec<(ObjectId, u64)>,
    minter: Minter,
    wal: Writer,
    torn_tails: u64,
}

/// Creates an empty object space in `dir`, which must be missing or empty (C13).
pub fn init(dir: &Path) -> Result<(), OpenError> {
    fs::create_dir_all(dir)?;
    if fs::read_dir(dir)?.next().is_some() {
        return Err(OpenError::AlreadyInitialized);
    }
    fs::create_dir_all(wal::stream_dir(dir))?;
    wal::sync_dir(&dir.join("wal"))?;
    wal::sync_dir(dir)?;
    if let Some(parent) = dir.parent() {
        wal::sync_dir(parent)?;
    }
    let mut sb = Superblock { generation: 0, uuid: space::random_uuid()?, next_lease: 1, active_ckpt: 0 };
    space::write(dir, &mut sb)?;
    Ok(())
}

/// Recovery, read only: the objects the space's WAL holds, by the version rule (section 12).
pub fn recover(dir: &Path) -> Result<(HashMap<ObjectId, Object>, wal::ScanEnd, Superblock), OpenError> {
    let mut sb = match space::read(dir) {
        Some(sb) => sb,
        None if dir.join("wal").exists() => return Err(OpenError::Corrupt("no valid superblock copy".into())),
        None => return Err(OpenError::NotInitialized),
    };
    if sb.active_ckpt != 0 {
        return Err(OpenError::Unsupported(format!("checkpoint {} (checkpoints are a later slice)", sb.active_ckpt)));
    }
    let mut objects = HashMap::new();
    let mut bad = None;
    let mut max_lease = 0;
    let end = wal::scan(dir, &sb.uuid, |r| {
        max_lease = max_lease.max(r.id.lease());
        if bad.is_none() {
            bad = replay(&mut objects, r).err();
        }
    })?;
    if let Some(b) = bad {
        return Err(OpenError::Corrupt(b));
    }
    // A superblock that fell back to an older copy must not hand out a lease the log already used.
    sb.next_lease = sb.next_lease.max(max_lease + 1);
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
    /// Recovers the space in `dir`, reserves a fresh mint lease (C12), and starts a new WAL
    /// segment. Nothing is served before this returns.
    pub fn open(dir: &Path) -> Result<Shard, OpenError> {
        Self::open_with(dir, DEFAULT_SEGMENT_BYTES)
    }

    pub fn open_with(dir: &Path, segment_bytes: u64) -> Result<Shard, OpenError> {
        let lock = fs::OpenOptions::new().write(true).create(true).truncate(false).open(dir.join("lock"))?;
        lock.try_lock().map_err(|_| OpenError::InUse)?;
        let (objects, end, mut sb) = recover(dir)?;
        wal::sync_segments(dir);
        let lease = sb.next_lease;
        if lease >= 1 << 56 {
            return Err(OpenError::Unsupported("mint leases exhausted".into()));
        }
        sb.next_lease += 1;
        space::write(dir, &mut sb)?;
        let wal = Writer::open(dir, sb.uuid, end.next_lsn, segment_bytes)?;
        Ok(Shard {
            _lock: lock,
            objects,
            tombstones: Vec::new(),
            minter: Minter::new(lease),
            wal,
            torn_tails: end.torn_tails,
        })
    }

    pub fn durable_lsn(&self) -> u64 {
        self.wal.durable_lsn()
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

    /// Group commit: every record logged so far becomes durable; tombstones whose delete is
    /// durable are dropped.
    pub fn commit(&mut self) -> u64 {
        self.wal.flush();
        let durable = self.wal.durable_lsn();
        let objects = &mut self.objects;
        self.tombstones.retain(|&(id, lsn)| {
            if lsn > durable {
                return true;
            }
            if objects.get(&id).is_some_and(|o| o.deleted && o.last_lsn == lsn) {
                objects.remove(&id);
            }
            false
        });
        durable
    }

    pub fn ready(&self, p: Pending) -> Result<Reply, Pending> {
        if p.wait_lsn > self.wal.durable_lsn() {
            return Err(p);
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

    /// `durable` says whether the reply waited for durability (refusals do not), as the C++ engine reports it.
    fn reply(&self, status: Status, id: ObjectId, version: u64, wait_lsn: u64) -> Pending {
        Pending { reply: Reply { status, app_code: 0, version, durable: false, id, result: Vec::new() }, wait_lsn }
    }

    fn rejected(&self, rej: Reject, id: ObjectId, version: u64) -> Pending {
        let mut p = self.reply(Status::BadArgs, id, version, 0);
        if let Reject::App(code) = rej {
            p.reply.status = Status::App;
            p.reply.app_code = code;
        }
        p
    }

    /// Missing, or a tombstone: E_NOT_FOUND, by default only once the delete is durable.
    fn not_found(&self, id: ObjectId, opts: &ExecOptions) -> Pending {
        let lsn = match self.objects.get(&id) {
            Some(o) if !opts.allow_undurable => o.last_lsn,
            _ => 0,
        };
        self.reply(Status::NotFound, id, 0, lsn)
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
        let mut payload = vec![0u8; t.initial_size];
        if let Err(rej) = (op.validate)(&payload, args) {
            return self.rejected(rej, ObjectId::NULL, 0);
        }
        apply(&mut payload, args);
        let o = Object { type_id, schema_ver: t.schema_ver, version: 1, payload, last_lsn: 0, deleted: false };
        assert!(self.objects.insert(id, o).is_none(), "ObjectID minted twice: {id}");
        let lsn = self.log(RecType::Create, id);
        self.reply(Status::Ok, id, 1, lsn)
    }

    pub fn execute(&mut self, id: ObjectId, op_id: u32, args: &[u8], opts: ExecOptions) -> Pending {
        let Some(obj) = self.objects.get(&id).filter(|o| !o.deleted) else {
            return self.not_found(id, &opts);
        };
        let (t, op) = match op_desc(op_id) {
            Some((t, op)) if matches!(op.apply, Apply::Read(_) | Apply::Mutate(_)) => (t, op),
            _ => return self.reply(Status::UnknownOp, id, 0, 0),
        };
        if t.type_id != obj.type_id {
            return self.reply(Status::TypeMismatch, id, 0, 0);
        }
        if args.len() > op.max_args {
            return self.reply(Status::BadArgs, id, 0, 0);
        }
        if opts.expected_version != 0 && opts.expected_version != obj.version {
            return self.reply(Status::VersionConflict, id, obj.version, 0);
        }
        if let Err(rej) = (op.validate)(&obj.payload, args) {
            return self.rejected(rej, id, obj.version);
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
        let mut p = self.reply(Status::Ok, id, o.version, wait);
        p.reply.durable = o.last_lsn <= self.wal.durable_lsn();
        p.reply.result = result;
        p
    }

    pub fn delete(&mut self, id: ObjectId, opts: ExecOptions) -> Pending {
        let Some(obj) = self.objects.get(&id).filter(|o| !o.deleted) else {
            return self.not_found(id, &opts);
        };
        if opts.expected_version != 0 && opts.expected_version != obj.version {
            return self.reply(Status::VersionConflict, id, obj.version, 0);
        }
        let t = type_desc(obj.type_id).expect("objects have registered types");
        if let Some(op) = t.delete_op.and_then(|d| t.op(d))
            && let Err(rej) = (op.validate)(&obj.payload, &[])
        {
            return self.rejected(rej, id, obj.version);
        }
        let obj = self.objects.get_mut(&id).unwrap();
        obj.version += 1;
        obj.deleted = true;
        obj.payload = Vec::new();
        let version = obj.version;
        let lsn = self.log(RecType::Delete, id);
        self.tombstones.push((id, lsn));
        let wait = if opts.durability == Durability::Durable { lsn } else { 0 };
        self.reply(Status::Ok, id, version, wait)
    }
}
