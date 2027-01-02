use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, TryLockError};
use std::hint::black_box;
use std::io;
use std::mem::replace;
use std::net::{SocketAddrV4, TcpListener};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use crate::ckpt::{self, Checkpointer, Done, Manifest, Place, Progress};
use crate::clock::now_ns;
use crate::cluster::{Home, Map};
use crate::crc32c::crc32c_from;
use crate::followup::{FollowUps, Intake, IntakeGauges, Item, Parcel};
use crate::id::{IdMap, Minter, ObjectId, SLOTS, le64};
use crate::index::{Index, MAX_KEY};
use crate::lease::{Block, FIRST_BLOCK_LEASE, Leases};
use crate::links::{self, Generation};
use crate::node;
use crate::node_link::{self, Event, LinkGauges, NodeLinks, Shared};
use crate::part::{CkptConfig, PartGauges, PartWriter};
use crate::placement::Placement;
use crate::replica::{About, Line, LinkStats, Receiver, u32_at};
use crate::seed;
use crate::sender::{Greeting, LEASE, Replica, Sender as Link, Shipped, greet};
use crate::session::{self, Seq, Session, request_hash};
use crate::slot;
use crate::space::{self, Superblock};
use crate::sys::boot_ns;
use crate::table::Table;
use crate::types::{
    Apply, CATALOG, FIRST_USER_TYPE, FollowUp, OpDesc, Pair, Reject, Status, TypeDesc, is_index, largest_record,
    op_desc, type_desc,
};
use crate::wal::{self, Notify, RecType, Record, Writer};
use crate::xnode::Links;

mod moves;
pub use moves::{Chain, Image, Limits, Report, Step};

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
    /// A mutation in a session runs once, however often it is sent (docs/RETRIES.md). Nothing else looks at it.
    pub session: Option<Seq>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reply {
    pub status: Status,
    pub app_code: u16,
    pub version: u64,
    pub durable: bool,
    /// Answered from the session: it ran before. With `Overloaded`: ask again, under the same number.
    pub replayed: bool,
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
    away: bool,
    create: bool,
}

impl Pending {
    /// It is for a client of another shard: as in C++ a small result then counts for nothing.
    pub fn away(mut self) -> Pending {
        self.away = true;
        self
    }

    fn cost(&self) -> u64 {
        let n = self.reply.result.len();
        WAITER + if self.away && n <= SMALL { 0 } else { n as u64 }
    }

    /// The record whose commit it waits for; 0 for none.
    pub fn wait_lsn(&self) -> u64 {
        self.wait_lsn
    }
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Object {
    pub type_id: u32,
    pub schema_ver: u16,
    pub version: u64,
    pub payload: Vec<u8>,
    last_lsn: u64,
    deleted: bool,
}

impl From<&Record<'_>> for Object {
    fn from(r: &Record) -> Object {
        Object {
            type_id: r.type_id,
            schema_ver: r.schema_ver,
            version: r.version,
            payload: r.payload.to_vec(),
            last_lsn: r.lsn,
            deleted: r.rec_type == RecType::Delete,
        }
    }
}

impl Object {
    /// The record's LSN; 1 in memory. `rest`: of its atomic group, the bytes still to come.
    fn log(&mut self, wal: &mut Option<Writer>, rec_type: RecType, id: ObjectId, rest: usize) -> u64 {
        let append =
            |w: &mut Writer| w.append(rec_type, self.type_id, id, self.version, self.schema_ver, &self.payload, rest);
        self.last_lsn = wal.as_mut().map_or(1, append);
        self.last_lsn
    }

    /// Its key in the index.
    fn key(&self) -> &[u8] {
        type_desc(self.type_id).expect("objects have registered types").key(&self.payload)
    }

    /// What it has to send again after a start.
    fn unfinished(&self) -> Vec<(ObjectId, FollowUp)> {
        (type_desc(self.type_id).expect("objects have registered types").resume)(&self.payload)
    }

    /// As a checkpoint holds it. None: deleted.
    pub(crate) fn image(&self, id: ObjectId) -> Option<Record<'_>> {
        (!self.deleted).then_some(Record {
            lsn: self.last_lsn,
            rec_type: RecType::Image,
            type_id: self.type_id,
            id,
            version: self.version,
            schema_ver: self.schema_ver,
            group_next: false,
            payload: &self.payload,
        })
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
    objects: Table,
    tombstones: VecDeque<(ObjectId, u64)>,
    index: Index,
    /// The newest connection that used each session held here (AFR-R-62).
    newest: IdMap<u64>,
    follow_ups: FollowUps,
    /// Objects with something unfinished.
    open: IdMap<()>,
    /// Those that are still to send it again in this pass.
    resuming: Vec<ObjectId>,
    /// Another pass follows.
    resume: bool,
    /// Another shard may still go by the map before, so none of it is sent yet.
    adopting: bool,
    minter: Minter,
    block: Block,
    /// The superblock's; 0 in memory.
    term: u64,
    /// Of the slot map.
    map_epoch: u32,
    /// None in memory: what is applied counts as durable at once.
    wal: Option<Writer>,
    admission: Admission,
    intake: Intake,
    stats: Stats,
    torn_tails: u64,
    ckpt: CkptConfig,
    part: Option<PartWriter>,
    parts: PartGauges,
    progress: Arc<Progress>,
    /// None in memory.
    line: Option<Arc<Line>>,
    /// It only takes what its primary sends.
    standby: bool,
    /// The end of the log this start found.
    recovered: u64,
    pair: Option<Standby>,
    /// The highest lease of any ID here.
    max_lease: u64,
    receiver: Option<Receiver>,
    /// Shared by all the space's shards. After `wal`: dropping that waits for the write in flight.
    _lock: Option<Arc<fs::File>>,
    /// Its place in a cluster.
    home: Option<Home>,
    /// The record of each slot that took part in a move.
    states: moves::States,
    /// Of slots that are being staged: which chain does it, and for which move.
    staging: BTreeMap<u16, (u64, u64)>,
    tokens: u64,
    /// Slots that are this group's and lack a proof, with the move they came by: that was said.
    lacking: BTreeMap<u16, u64>,
    /// Its links to other groups.
    abroad: NodeLinks,
    /// The first record here that an answer waits for the standby to have, and since when.
    unshipped: (u64, u64),
    /// Nothing is read from those links, as too much waits that came over them.
    paused: bool,
    /// That another node sent a follow-up to an op that is none was said.
    odd: bool,
}

/// A primary's standby, and whether an OK stands for both copies.
struct Standby {
    link: Link,
    /// An OK waits for the standby when `alone` is false.
    sync: bool,
    /// The standby was away for too long: this node's copy is enough until it is back.
    alone: bool,
    /// How long that is. 0: for ever.
    patience: u64,
    /// That is over, but it may not go on alone: the standby may still serve reads, or there are witnesses.
    blocked: bool,
    witnessed: bool,
    /// The standby has held everything on this link, or did when it last was asked.
    paired: bool,
    /// It has held everything since this start, so all that was recovered.
    proven: bool,
}

/// What the admin port says of a primary's shard.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct PairStats {
    pub live: bool,
    /// It goes on without its standby.
    pub alone: bool,
    /// An OK now stands for both copies; or it waits.
    pub both: bool,
    pub waits: bool,
    /// It would go on alone, but may not.
    pub blocked: bool,
    /// The standby holds all that is durable here, shown on the link there is.
    pub ready: bool,
    /// It came back without what it had acknowledged.
    pub regressed: bool,
    /// It lacks records that are gone, or holds others.
    pub lost: bool,
    pub shipped: Shipped,
    pub kept_bytes: u64,
    /// Records on this disk that the standby has not acknowledged.
    pub unacked: u64,
}

impl Standby {
    fn holds(&self) -> bool {
        self.sync && !self.alone
    }

    /// Goes on with the link, and with whether OKs wait for it. `here`: how far this node's disk is.
    fn poll(&mut self, here: u64, node: &Progress, shard: u16) -> bool {
        self.link.lend(self.holds());
        let did = self.link.poll();
        if self.link.fenced() {
            node.fenced.store(true, Release);
            return true;
        }
        let holds_all = self.link.holds(here);
        if self.link.regressed() && holds_all {
            self.link.recovered();
        }
        if !self.sync {
            return did;
        }
        let now = boot_ns();
        let ready = self.holds() && holds_all && now < self.link.lease_until();
        self.paired = ready || (self.paired && self.link.keeps_up());
        if ready && !self.proven {
            self.proven = true;
            node.unproven.fetch_sub(1, Release);
        }
        let did = self.link.prove(ready.then_some(here)) || did;
        let away = self.link.down_since().filter(|_| !self.link.live());
        let overdue = !self.alone && self.patience != 0 && away.is_some_and(|t| now >= t + self.patience);
        self.blocked = overdue && (self.witnessed || now < self.link.lent_until());
        if overdue && !self.blocked {
            eprintln!("snc: shard {shard}: standby unreachable, continuing without it");
            self.alone = true;
        } else if self.alone && holds_all {
            eprintln!("snc: shard {shard}: standby caught up, replication is synchronous again");
            self.alone = false;
        }
        did
    }
}

/// A directory that ever minted from its own counter never takes a lease block (AD-1).
pub(crate) fn refuse_counter(sb: &Superblock) -> Result<(), OpenError> {
    if sb.lease_hi == 0 && (2..=FIRST_BLOCK_LEASE).contains(&sb.next_lease) {
        return Err(OpenError::Lease(
            "this data directory minted IDs from its own counter (no lease blocks), so it never joins a lease \
             authority, a replicated pair or a cluster (AD-1): start a new directory with lease blocks"
                .into(),
        ));
    }
    Ok(())
}

/// Where a space comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Found,
    Made,
    Seeded,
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
    pub intake: Intake,
    pub ckpt: CkptConfig,
    pub rebind: Option<Rebind>,
    /// Open it as a primary's copy.
    pub standby: bool,
    /// Of a primary.
    pub replica: Option<Replica>,
    /// Where this node sends its last checkpoint to a new standby.
    pub seeds: Option<SocketAddrV4>,
    /// HOST:PORT that a standby without a space gets one from.
    pub seed_from: Option<String>,
    /// The space a new directory joins; None: a new one.
    pub uuid: Option<[u8; 16]>,
    /// Refuse a space that is there after all: nobody compared it with its standby's.
    pub expect_new: bool,
    /// Whether a primary may start, by what its standby answered for each shard. It ends the process if not.
    pub compared: Option<Compared>,
    /// What the operator says that a directory without a role is.
    pub adopt: Option<Adopt>,
    pub cluster: Option<Home>,
    /// Asks for the placement after everything that was decided before. None: there is no control plane, and no moves.
    pub placement: Option<Decided>,
    /// Tests: what happens at the end of the start barrier.
    pub halt: Option<Halt>,
    pub links: links::From,
    pub xnode: node_link::Config,
}

/// None: nobody answered.
pub type Decided = Arc<dyn Fn() -> Option<Placement> + Send + Sync>;

#[derive(Clone, Copy, Debug)]
pub enum Halt {
    Hold(Duration),
    Crash,
}

impl Halt {
    pub(crate) fn here(self) {
        match self {
            Halt::Hold(time) => {
                eprintln!("debug: start barrier held {} ms before role primary", time.as_millis());
                thread::sleep(time);
            }
            Halt::Crash => {
                eprintln!("debug: crash before role primary");
                std::process::exit(9);
            }
        }
    }
}

pub type Compared = Arc<dyn Fn(&[Probe]) + Send + Sync>;

/// How long each shard of a standby has to answer that.
const PATIENCE: Duration = Duration::from_secs(2);

/// A shard here and its standby's (docs/AFR_RESTART_YIELD_BUILD_PLAN.md S3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub next_lsn: u64,
    /// None: it did not answer.
    pub standby: Option<Greeting>,
    /// The checksum here of the last record there; None: that record is not here.
    pub here: Option<u32>,
}

/// Whether a space of that ID and term may be adopted as a primary's.
pub type Judge = Arc<dyn Fn(&[u8; 16], u64) -> Result<(), String> + Send + Sync>;

#[derive(Clone)]
pub enum Adopt {
    Primary(Judge),
    Standby,
}

/// After a refound (docs/AFR_AUTHORITY_REFOUND.md 4.2): a directory that took its blocks from `old`, and used none at or
/// above `floor`, goes on with those of `new`.
#[derive(Clone, Copy, Debug)]
pub struct Rebind {
    pub old: u64,
    pub new: u64,
    pub floor: u64,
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

/// Follow-ups here above which no client begins another change, C++'s `kEmitBacklog`.
pub(crate) const BACKLOG: u64 = 1024;
/// Recovered objects a turn sends again for.
const PAGE: usize = 256;

/// What one waiter counts for besides its result: C++'s sizeof(Waiter), so both refuse at the same load.
const WAITER: u64 = 256;
/// What a message between shards holds without another block.
const SMALL: usize = 16;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Stats {
    pub refused_wal_buffer: u64,
    pub refused_waiter: u64,
    /// Answers from a session among them.
    pub refused_replay: u64,
    /// Requests refused for too many follow-ups: from another shard, and to begin an exchange.
    pub refused_owner: u64,
    pub refused_exchange: u64,
    /// Times a follow-up found no room in the log.
    pub gated: u64,
    /// Recovered objects that sent again what they had open.
    pub resumed: u64,
    pub resume_passes: u64,
    pub resume_triggers: u64,
    /// Asked for while one was under way or to come.
    pub resume_coalesced: u64,
    /// Times that nothing was read from other groups, as too much waited here.
    pub link_pauses: u64,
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
            intake: Intake::default(),
            ckpt: CkptConfig::default(),
            rebind: None,
            standby: false,
            replica: None,
            seeds: None,
            seed_from: None,
            uuid: None,
            expect_new: false,
            compared: None,
            adopt: None,
            cluster: None,
            links: links::From::default(),
            placement: None,
            halt: None,
            xnode: node_link::Config::default(),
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
    let lock = Arc::new(lock(dir)?);
    let cfg = Config { allow_unchecked, ..Config::default() };
    let block = create(dir, leases, 1, &cfg)?.expect("a primary's");
    let mut sb = superblock(dir)?;
    first_checkpoint(dir, &mut sb, 1, &cfg, &lock)?;
    sb.hold(block, 1);
    Ok(space::write(dir, &mut sb)?)
}

/// The rebind this directory still needs: None if it was not asked for, or done before. `verified`: the authority in its
/// `lease_authority` file.
fn rebinds(cfg: &Config, sb: &Superblock, verified: Option<u64>) -> Result<Option<Rebind>, OpenError> {
    let refuse = |m: &str| Err(OpenError::Lease(format!("--rebind-authority: this directory records {m}")));
    let Some(r) = cfg.rebind else { return Ok(None) };
    let on_record: Vec<u64> = [sb.lease_authority].into_iter().filter(|&a| a != 0).chain(verified).collect();
    if on_record.is_empty() {
        return refuse("no lease authority to rebind");
    }
    if on_record.iter().any(|&a| a != r.old && a != r.new) {
        return refuse("another lease authority");
    }
    Ok(Some(r).filter(|r| on_record.contains(&r.old)))
}

/// One above every lease the directory shows, also in what a checkpoint has made redundant.
pub fn high_water(dir: &Path, sb: &Superblock) -> Result<u64, OpenError> {
    let mut seen = 0;
    let mut see = |r: &Record| seen = seen.max(r.id.lease());
    if sb.active_ckpt != 0 {
        let m = Manifest::read(dir, sb.active_ckpt, &sb.uuid)?;
        (0..m.shards()).try_for_each(|s| m.load(dir, s, &sb.uuid, &mut see).map(drop))?;
    }
    for s in wal::streams(dir)? {
        if let Some(&first) = wal::segments(dir, s)?.first() {
            wal::scan(dir, s, &sb.uuid, first, &mut see)?;
        }
    }
    Ok(sb.lease_hi.max(sb.next_lease).max(seen + 1))
}

/// A cluster's member has as many as its group: another number here is another group's directory, or none's
/// (docs/SHARD_COUNT_D3.md).
fn same_shards(dir: &Path, shards: u16) -> Result<(), OpenError> {
    let Some(sb) = read_superblock(dir)?.filter(|sb| sb.active_ckpt != 0) else { return Ok(()) };
    let has = Manifest::read(dir, sb.active_ckpt, &sb.uuid)?.shards();
    if has == shards {
        return Ok(());
    }
    Err(OpenError::Unsupported(format!(
        "cluster: data directory {} holds {has} shards, but its group has {shards}; refusing to remap a cluster member's \
         state (docs/SHARD_COUNT_D3.md)",
        dir.display()
    )))
}

/// Makes a space of generation 1, without a checkpoint and without a lease (rule N, docs/RUST_STAGE2_DESIGN.md), and
/// takes the block it will hold, unless it is a standby's. The caller holds the directory's lock.
fn create(dir: &Path, leases: &Leases, shards: u16, cfg: &Config) -> Result<Option<Block>, OpenError> {
    let leftover = fs::read_dir(dir)?.next().is_some();
    if leftover && (!matches!(space::read(dir), Ok(None)) || !unfinished_init(dir, cfg.standby)?) {
        return Err(OpenError::AlreadyInitialized);
    }
    let mut sb = Superblock::new(cfg.uuid.map_or_else(space::random_uuid, Ok)?);
    rebinds(cfg, &sb, None)?;
    let block = if cfg.standby { None } else { Some(leases.take(shards.into(), &sb)?) };
    if leftover {
        space::remove_files(dir)?;
        let _ = fs::remove_dir(wal::stream_dir(dir, 0));
        let _ = fs::remove_dir(dir.join("wal"));
    }
    node::write_fence(dir, cfg.io_fence_adopt)?;
    node::write_role(dir, cfg.standby)?;
    wal::make_dirs(&wal::stream_dir(dir, 0))?;
    if let Some(parent) = dir.parent() {
        wal::sync_dir(parent)?;
    }
    let made = space::create_files(dir).map_err(OpenError::Io);
    if let Err(e) = made.and_then(|_| space::require_placement(dir, cfg.allow_unchecked).map_err(OpenError::Placement))
    {
        // Undo only what this attempt made; anything else stays, and a retry then refuses.
        if !matches!(e, OpenError::Io(_)) {
            let _ = space::remove_files(dir);
            node::remove(dir);
        }
        let _ = fs::remove_dir(wal::stream_dir(dir, 0));
        let _ = fs::remove_dir(dir.join("wal"));
        return Err(e);
    }
    space::write(dir, &mut sb)?;
    Ok(block)
}

/// Finishes what `create` began: every stream's empty first segment, then checkpoint 1, in generation 2. A crash
/// anywhere before leaves a space that `never_served` still knows.
fn first_checkpoint(
    dir: &Path,
    sb: &mut Superblock,
    shards: u16,
    cfg: &Config,
    lock: &Arc<fs::File>,
) -> Result<(), OpenError> {
    space::restore(dir)?;
    for s in 0..shards {
        wal::make_dirs(&wal::stream_dir(dir, s))?;
        wal::new_segment(dir, s, &sb.uuid, 1, cfg.segment_bytes)?;
    }
    Ok(ckpt::first(dir, sb, shards, lock)?)
}

/// Of a space without a lease: whether that proves that nobody was ever served from it (rule N), and nothing newer was
/// lost. Read before anything is repaired.
fn never_served(dir: &Path, sb: &Superblock) -> Result<bool, OpenError> {
    let new = matches!((sb.generation, sb.active_ckpt), (1, 0) | (2, 1));
    if !new || !space::never_leased(dir, sb.active_ckpt != 0).map_err(OpenError::Corrupt)? {
        return Ok(false);
    }
    for s in wal::streams(dir)? {
        if wal::named_spare(dir, s, &sb.uuid)?.is_some() || wal::scan(dir, s, &sb.uuid, 1, |_| {})?.next_lsn > 1 {
            return Ok(false);
        }
    }
    Ok(true)
}

fn slot_crc(shards: u16, epoch: u32) -> u32 {
    let owners: Vec<u8> = (0..SLOTS as u16).flat_map(|slot| (slot % shards).to_le_bytes()).collect();
    crc32c_from(u32::from(shards).wrapping_add(epoch - 1), &owners)
}

fn crc_of(about: &About, lsn: u64) -> Option<u32> {
    let mut crc = None;
    wal::read_range(&about.line.dir, about.shard, &about.uuid, lsn, lsn + 1, |r, at, _| {
        crc = (at == lsn).then(|| u32_at(r, 0));
        true
    });
    crc
}

pub(crate) fn one_copy(dir: &Path) -> OpenError {
    OpenError::Unsupported(format!(
        "a superblock copy in {} is missing or damaged, and a first lease block needs both (AD-2): if it is a standby \
         whose role file reads \"standby\", restart it once as one to rewrite it; otherwise reseed it",
        dir.display()
    ))
}

/// The operator names the role of a directory from before roles, never another than the one on record
/// (docs/LEGACY_ROLE.md).
fn may_adopt(dir: &Path, adopt: &Adopt, standby: bool) -> Result<(), OpenError> {
    let want = match adopt {
        Adopt::Primary(_) if standby => {
            return Err(OpenError::Unsupported("--adopt-role primary contradicts --standby".into()));
        }
        Adopt::Standby if !standby => {
            return Err(OpenError::Unsupported(
                "--adopt-role standby needs --standby (it adopts the directory to run as a standby)".into(),
            ));
        }
        Adopt::Primary(_) => "primary",
        Adopt::Standby => "standby",
    };
    let Some(sb) = read_superblock(dir)? else {
        let why = format!("--adopt-role: {} has no superblock (nothing to adopt)", dir.display());
        return Err(OpenError::Unsupported(why));
    };
    let role = node::role_name(dir);
    if (role != "missing" || sb.tracks_role()) && role != want {
        return Err(OpenError::Unsupported(format!(
            "--adopt-role {want}: data directory {} already has role {role} (a recorded role is never overridden)",
            dir.display()
        )));
    }
    Ok(())
}

/// Whether a primary may start on what was a standby's, or may have been.
fn take_over(dir: &Path, cfg: &Config, sb: &Superblock, legacy: bool, verified: Option<u64>) -> Result<(), OpenError> {
    if !legacy {
        return verified.map(drop).ok_or_else(|| {
            OpenError::Unsupported(
                "this data directory may hold a standby's records and never verified its lease authority with a \
                 primary: it does not start as a primary"
                    .into(),
            )
        });
    }
    let Some(Adopt::Primary(judge)) = &cfg.adopt else {
        return Err(OpenError::Unsupported(format!(
            "legacy data directory {}: no role file and no role tracking (written by a binary from before role files), \
             so it may hold a standby's prefix and does not start as a primary. Start it once with --standby \
             [--adopt-role standby] if it is a standby's, or with --adopt-role primary if it is its group's primary's \
             own disk (checked against the group's other members, then started through the start barrier)",
            dir.display()
        )));
    };
    judge(&sb.uuid, sb.term).map_err(OpenError::Unsupported)?;
    eprintln!("snc: legacy data directory adopted as a primary's; start barrier before serving");
    Ok(())
}

/// One engine per data directory: the C++ engine locks the directory itself too, so they exclude each other.
/// It holds until the file is closed, also when the directory gets another name.
pub fn lock(dir: &Path) -> Result<fs::File, OpenError> {
    let d = fs::File::open(dir)?;
    let was = d.metadata()?;
    if !was.is_dir() {
        return Err(OpenError::Unsupported(format!("data directory {} is not a directory", dir.display())));
    }
    match d.try_lock() {
        // Moved away between the two: it is not the directory of that name any more.
        Ok(()) if fs::metadata(dir)?.ino() != was.ino() => Err(OpenError::InUse),
        Ok(()) => Ok(d),
        Err(TryLockError::WouldBlock) => Err(OpenError::InUse),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// With no valid superblock copy: whether `dir` holds only what init makes before its first copy, so init
/// never finished and runs again (crash design rule 3). Anything else, a WAL segment above all, is damage.
fn unfinished_init(dir: &Path, standby: bool) -> io::Result<bool> {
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
        && node::may_become(dir, standby)
        && only(
            dir,
            &[
                "wal",
                "superblock.a",
                "superblock.b",
                "io_fence",
                "io_fence.tmp",
                "role",
                "role.tmp",
                "lost+found",
                "node",
                "node.tmp",
                "placement",
                "placement.tmp",
                "links_generation",
                "links_generation.tmp",
            ],
        )?
        && only(&dir.join("wal"), &["s000"])?
        && only(&wal::stream_dir(dir, 0), &[])?)
}

/// What a stream's files say: its objects by the version rule (section 12), and where its log ends.
type Recovered = (IdMap<Object>, wal::ScanEnd);

/// `m`: the space's checkpoint, whose images come first. Without one the whole log is read. `seeded`: just now, so the
/// images may be newer than the log, which the primary still has.
fn recover_stream(
    dir: &Path,
    uuid: &[u8; 16],
    s: u16,
    m: Option<&Manifest>,
    seeded: bool,
) -> Result<Recovered, OpenError> {
    let mut objects = IdMap::default();
    let mut bad = None;
    let mut max_lease = 0;
    let (mut from, mut reaches) = (1, 0);
    let mut take = |r: &Record| {
        max_lease = max_lease.max(r.id.lease());
        if r.rec_type == RecType::Image {
            reaches = reaches.max(r.lsn);
        }
        if bad.is_none() {
            let owned = m.map_or(Ok(()), |m| ckpt::check_owner(r.id, s, m.shards()));
            bad = owned.and_then(|()| replay(&mut objects, r).map_err(OpenError::Storage)).err();
        }
    };
    if let Some(m) = m {
        from = m.start_lsn[usize::from(s)];
        // Rule E (docs/RUST_STAGE2_DESIGN.md): reclaim never deletes the segment the replay begins in.
        let first = match wal::segments(dir, s) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            r => r?.first().copied(),
        };
        if first.is_none_or(|f| f > from) {
            return Err(OpenError::Storage(match first {
                Some(f) => format!("WAL missing records before {}", wal::segment_path(dir, s, f).display()),
                None => format!(
                    "WAL stream s{s:03} has no segment, but checkpoint {} needs it from LSN {from} on: acknowledged \
                     records may be lost. A standby whose seeding was cut short is seeded again, from its group's \
                     authority",
                    m.seq
                ),
            }));
        }
        m.load(dir, s, uuid, &mut take)?;
    }
    let end = wal::scan(dir, s, uuid, from, &mut take)?;
    if let Some(e) = bad {
        return Err(e);
    }
    // A checkpoint counts only once the log is durable up to all it holds (CC-3), which is what was before its start
    // and every image.
    let reaches = reaches.max(from - 1);
    if end.next_lsn <= reaches && !seeded {
        return Err(OpenError::Storage(format!(
            "WAL records missing from LSN {}: the checkpoint was taken with the log up to LSN {reaches}: {}. A \
             standby whose seeding was cut short is seeded again",
            end.next_lsn,
            wal::stream_dir(dir, s).display()
        )));
    }
    Ok((objects, wal::ScanEnd { max_lease, ..end }))
}

pub fn read_superblock(dir: &Path) -> Result<Option<Superblock>, OpenError> {
    space::read(dir).map_err(OpenError::Corrupt)
}

/// The newest there is, of a directory that was served.
fn superblock(dir: &Path) -> Result<Superblock, OpenError> {
    match read_superblock(dir)? {
        Some(sb) => Ok(sb),
        None if !unfinished_init(dir, false)? => {
            if fs::symlink_metadata(dir.join("wal")).is_ok() {
                wal::streams(dir)?; // says more exactly what is wrong
            }
            Err(OpenError::Corrupt(format!(
                "no valid SNC superblock in {} (data present: refusing to initialize, spec C13)",
                dir.display()
            )))
        }
        None => Err(OpenError::NotInitialized),
    }
}

fn manifest(dir: &Path, sb: &Superblock) -> Result<Option<Manifest>, OpenError> {
    (sb.active_ckpt != 0).then(|| Manifest::read(dir, sb.active_ckpt, &sb.uuid)).transpose()
}

/// Recovery of the whole space, read only: its objects, and the end of each stream.
#[allow(clippy::type_complexity)]
pub fn recover(dir: &Path) -> Result<(IdMap<Object>, Vec<wal::ScanEnd>, Superblock), OpenError> {
    let sb = superblock(dir)?;
    let m = manifest(dir, &sb)?;
    let mut objects = IdMap::default();
    let mut ends = Vec::new();
    let found = wal::streams(dir)?;
    for &s in &found {
        if let Some(first) = wal::named_spare(dir, s, &sb.uuid)? {
            return Err(OpenError::Storage(format!(
                "a start has to give WAL segment {first} of s{s:03} its name first"
            )));
        }
    }
    for s in m.as_ref().map_or(found, |m| (0..m.shards()).collect()) {
        let (o, end) = recover_stream(dir, &sb.uuid, s, m.as_ref(), false)?;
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
    m: &Manifest,
    seeded: bool,
    enter: impl Fn(u16) + Sync,
) -> Result<Vec<Recovered>, OpenError> {
    thread::scope(|t| {
        let started: Vec<_> = (0..m.shards())
            .map(|s| {
                let enter = &enter;
                t.spawn(move || {
                    enter(s);
                    recover_stream(dir, uuid, s, Some(m), seeded)
                })
            })
            .collect();
        started.into_iter().map(|t| t.join().expect("recovery")).collect()
    })
}

/// Rule L (docs/RUST_STAGE2_DESIGN.md): the streams the checkpoint does not name. Its writer had read all of them, or
/// they never held anything, so the last record of each object must agree with what was recovered.
fn leftovers(dir: &Path, uuid: &[u8; 16], recovered: &[Recovered]) -> Result<Vec<u16>, OpenError> {
    let shards = recovered.len() as u16;
    let left: Vec<u16> = wal::streams(dir)?.into_iter().filter(|&s| s >= shards).collect();
    let mut last: IdMap<(u16, u64, bool)> = IdMap::default();
    for &s in &left {
        let first = wal::segments(dir, s)?.first().copied().unwrap_or(1); // what came before is removed
        wal::scan(dir, s, uuid, first, |r| {
            if last.get(&r.id).is_none_or(|&(_, version, _)| version < r.version) {
                last.insert(r.id, (s, r.version, r.rec_type == RecType::Delete));
            }
        })?;
    }
    for (id, (s, version, deleted)) in last {
        // Of an equal version the bytes may differ: C++ forgets a settled transfer without a record.
        let agrees = match recovered[usize::from(owner(id, shards))].0.get(&id) {
            None => deleted,
            Some(now) => !deleted && now.version >= version,
        };
        if !agrees {
            return Err(OpenError::Storage(format!(
                "WAL stream s{s:03} is not one of the checkpoint's, and its last record of {id} (version {version}) \
                 does not agree with it: nothing was removed"
            )));
        }
    }
    Ok(left)
}

/// Gives each object to its owner among `shards`. A stream that goes on keeps its end, a new one begins at LSN 1, and an
/// object may leave the stream that logged it: its LSN there means nothing any more, and all of them are durable.
fn redistribute(recovered: Vec<Recovered>, shards: u16) -> Vec<Recovered> {
    let mut to: Vec<Recovered> = (0..shards).map(|_| (IdMap::default(), wal::ScanEnd::empty())).collect();
    for (s, (objects, end)) in recovered.into_iter().enumerate() {
        match to.get_mut(s) {
            Some(t) => t.1 = end,
            None => to[0].1.torn_tails += end.torn_tails,
        }
        for (id, o) in objects {
            to[usize::from(owner(id, shards))].0.insert(id, Object { last_lsn: 0, ..o });
        }
    }
    to
}

/// What the links of all shards share, if there is a number to be had.
fn share(links: Option<Generation>, cfg: &Config) -> Result<Option<Arc<Shared>>, OpenError> {
    let both = links.zip(cfg.cluster.as_ref());
    Ok(both.map(|(l, home)| Shared::new(l, home)).transpose()?)
}

/// The shard that owns `id` in a space of `shards` (include/snc/slot_map.h's default assignment).
pub fn owner(id: ObjectId, shards: u16) -> u16 {
    id.slot() % shards
}

fn check(r: &Record) -> Result<(), String> {
    let t = type_desc(r.type_id).ok_or_else(|| format!("LSN {}: unknown type {}", r.lsn, r.type_id))?;
    if r.schema_ver != t.schema_ver || !(t.check)(r.payload) {
        return Err(format!("LSN {}: payload fails type {} check", r.lsn, r.type_id));
    }
    Ok(())
}

/// Version-gated redo (C11), idempotent in LSN order: a stream's images, then its log. A delete forgets the object, so
/// an older record replayed after it would bring it back.
pub fn replay(objects: &mut IdMap<Object>, r: &Record) -> Result<(), String> {
    let newer = objects.get(&r.id).is_none_or(|o| o.version < r.version);
    match r.rec_type {
        RecType::Delete => {
            if newer {
                objects.remove(&r.id);
            }
        }
        RecType::Create | RecType::Update | RecType::Image => {
            check(r)?;
            if newer {
                objects.insert(r.id, Object::from(r));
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
        let (_, mut one) =
            Self::recovered(lock(dir)?, dir, leases, cfg, 1, (Origin::Found, None), None, |_| {}, |_| None)?;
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
    ) -> Result<(Checkpointer, Vec<Shard>), OpenError> {
        wal::make_dirs(dir)?;
        let lock = lock(dir)?;
        node::fence_wait(dir, cfg.io_fence_wait, cfg.io_fence_adopt)?; // a damaged record stops a new directory too
        if let Some(a) = &cfg.adopt {
            may_adopt(dir, a, cfg.standby)?;
        }
        if cfg.expect_new && read_superblock(dir)?.is_some() {
            return Err(OpenError::Unsupported(
                "a superblock appeared after the restart checks found none; not checked against the standby".into(),
            ));
        }
        let new = matches!(space::read(dir), Ok(None));
        if cfg.cluster.is_some() && !new {
            same_shards(dir, shards)?; // before anything here is changed
        }
        let mut links = None;
        if cfg.cluster.is_some() {
            links = Generation::open(&cfg.links, Some(dir), new)?;
            if let Some(l) = links.as_mut().filter(|_| new) {
                l.store()?; // a start cut short after this left a directory that is still new
            }
        }
        let seeded = match &cfg.seed_from {
            Some(from) if new => {
                let wal = fs::symlink_metadata(dir.join("wal")).is_ok();
                if dir.join("ckpt").exists() || (wal && !wal::streams(dir)?.is_empty()) {
                    return Err(OpenError::Unsupported(format!(
                        "seed_from: {} has data but no superblock; clear it first",
                        dir.display()
                    )));
                }
                if cfg.standby {
                    node::enter_standby(dir)?;
                }
                seed::fetch(dir, from, leases.authority(), cfg)?;
                true
            }
            _ => false,
        };
        let made = if seeded {
            (Origin::Seeded, None)
        } else {
            match create(dir, leases, shards, cfg) {
                Err(OpenError::AlreadyInitialized) => (Origin::Found, None),
                r => (Origin::Made, r?),
            }
        };
        Self::recovered(lock, dir, leases, cfg, shards, made, links, enter, |s| Some(notify(s)))
    }

    /// With the block taken for a new one; else a primary takes a fresh one.
    #[allow(clippy::too_many_arguments)]
    fn recovered(
        lock: fs::File,
        dir: &Path,
        leases: &Leases,
        cfg: &Config,
        shards: u16,
        (origin, block): (Origin, Option<Block>),
        mut links: Option<Generation>,
        enter: impl Fn(u16) + Sync,
        notify: impl Fn(u16) -> Option<Notify>,
    ) -> Result<(Checkpointer, Vec<Shard>), OpenError> {
        let (began, seeded) = (Instant::now(), origin == Origin::Seeded);
        let lock = Arc::new(lock);
        if let Some(what) = space::foreign_state(dir).map_err(OpenError::Corrupt)? {
            return Err(OpenError::Unsupported(format!("{what} written by another engine or a later build")));
        }
        let fenced = node::fence_wait(dir, cfg.io_fence_wait, cfg.io_fence_adopt)?; // before anything else is judged, as in C++
        let standby = cfg.standby;
        // Whoever proved an authority to the primary this was proves nothing to its next one (R-RL-2).
        let entering = standby && !node::is_standby(dir);
        let mut sb = superblock(dir)?;
        if sb.term == u64::MAX {
            return Err(OpenError::Corrupt("the superblock's term is not a valid one".into()));
        }
        wal::streams(dir)?;
        refuse_counter(&sb)?;
        let verified = if entering { None } else { node::read_authority(dir)? };
        let rebind = rebinds(cfg, &sb, verified)?;
        // It was a standby's, or may have been: it is a primary's once all it recovered is served as one.
        let role = node::role_name(dir);
        let taking_over = !standby && role != "primary";
        let legacy = taking_over && role == "missing" && !sb.tracks_role();
        if taking_over {
            take_over(dir, cfg, &sb, legacy, verified)?;
            eprintln!("snc: data directory role {role}: start barrier before serving");
            if let Some(a) = verified {
                if sb.lease_authority != 0 && sb.lease_authority != a {
                    return Err(OpenError::Lease(
                        "the lease authority is not the one this directory took blocks from".into(),
                    ));
                }
                sb.lease_authority = a;
            }
        }
        let mut home = cfg.cluster.clone();
        let ask = cfg.placement.as_ref().filter(|_| taking_over);
        if let (Some(ask), Some(h)) = (ask, &mut home) {
            let Some(p) = ask() else {
                let what = if legacy {
                    "has no recorded role (a legacy directory may hold a standby's lossy prefix)"
                } else {
                    "was last a standby (its records may be a lossy prefix)"
                };
                return Err(OpenError::Unsupported(format!(
                    "start barrier: this data directory {what}, so the placement must be read linearizably before it \
                     serves, and the control plane did not answer"
                )));
            };
            h.adopt(&p);
        }
        let fresh = !taking_over
            && sb.lease_hi == 0
            && sb.lease_authority == 0
            && sb.next_lease == 1
            && (!standby || sb.active_ckpt == 0);
        if standby {
            let on_record = [sb.lease_authority, verified.unwrap_or(0)];
            let ok = |a: u64| a == 0 || a == leases.authority() || rebind.is_some_and(|r| r.old == a);
            if !on_record.into_iter().all(ok) {
                let why = "the lease authority is not the one this directory took blocks from";
                return Err(OpenError::Lease(why.into()));
            }
        } else if taking_over && sb.lease_hi == 0 {
            if !space::both_copies(dir)? {
                return Err(one_copy(dir));
            }
        } else if !fresh && (sb.lease_hi == 0 || sb.lease_authority == 0) {
            return Err(OpenError::Lease(
                "this data directory has no lease authority on record but held a lease block (N2): it never adopts \
                 one; reseed it from a verified peer"
                    .into(),
            ));
        }
        if fresh && !never_served(dir, &sb)? {
            return Err(OpenError::Lease(format!(
                "{} has no lease on record, and nothing proves that nobody was ever served from it (rule N): a later \
                 superblock copy may be lost, and records with it",
                dir.display()
            )));
        }
        let first = sb.active_ckpt == 0;
        if first && !fresh {
            return Err(OpenError::Unsupported(format!(
                "{} has no checkpoint on record, so nothing shows whether a part of its log is missing (rule N): start \
                 it with the C++ snc_server and --checkpoint-s until a checkpoint is taken",
                dir.display()
            )));
        }
        let history = node::read_history(dir)?;
        if origin == Origin::Found {
            space::require_placement(dir, cfg.allow_unchecked).map_err(OpenError::Placement)?; // else by create
        }
        let mut before_serving = None;
        if first {
            let from = Instant::now();
            first_checkpoint(dir, &mut sb, shards, cfg, &lock)?;
            before_serving = Some(from.elapsed());
        }
        let m = Manifest::read(dir, sb.active_ckpt, &sb.uuid)?;
        if cfg.cluster.is_some() {
            same_shards(dir, shards)?;
        }
        let (was, remapped) = (m.shards(), m.shards() != shards);
        let Some(epoch) = m.epoch.checked_add(remapped.into()) else {
            return Err(OpenError::Unsupported(format!("the shard count of {} changed too often", dir.display())));
        };
        wal::adopt_spares(dir, &sb.uuid)?;
        if let Some(r) = rebind {
            if high_water(dir, &sb)? > r.floor {
                return Err(OpenError::Lease(
                    "--rebind-authority: this directory used leases above the refound floor: reseed it".into(),
                ));
            }
            sb.lease_authority = r.new;
        }
        let mut recovered = recover_shards(dir, &sb.uuid, &m, seeded, |s| {
            if s < shards {
                enter(s);
            }
        })?;
        let left = leftovers(dir, &sb.uuid, &recovered)?;
        let holds = recovered.iter().any(|(o, end)| !o.is_empty() || end.next_lsn > 1);
        if let (true, true, Err(what)) = (standby, holds, &history) {
            return Err(OpenError::Unsupported(format!(
                "standby data directory {} holds data but {what} history file (written before AFR-R-33, or damaged), so it \
                 may hold another history than its primary's. Reseed it: clear the directory and start with --seed-from",
                dir.display()
            )));
        }
        let block = match block {
            None if !standby => Some(leases.take(shards.into(), &sb)?),
            b => b,
        };
        if block.is_some_and(|b| recovered.iter().any(|(_, end)| end.max_lease >= b.lo)) {
            return Err(OpenError::Lease("an ID in this directory is in the fresh lease block".into()));
        }
        if !fenced {
            node::write_fence(dir, cfg.io_fence_adopt)?;
        }
        (0..was).for_each(|s| wal::sync_segments(dir, s));
        let ends: Vec<_> = (0..)
            .zip(&recovered)
            .map(|(s, (_, end))| (end.hole, if s < shards { end.next_lsn } else { 1 })) // that stream goes
            .collect();
        let history = node::open_history(dir, history, fresh, remapped, standby, &ends)?;
        let of_history = history;
        let line = |orders| Arc::new(Line::new(dir, leases.authority(), of_history, verified.is_some(), orders));
        let replica = cfg.replica.as_ref().filter(|_| !standby); // a standby's is for after its promotion
        if let (Some(compared), Some(to)) = (&cfg.compared, replica) {
            let line = line(channel().0);
            let probe = |shard| {
                let about = About {
                    uuid: sb.uuid,
                    shard,
                    shards,
                    slot_crc: slot_crc(shards, epoch),
                    term: sb.term,
                    line: line.clone(),
                };
                let next_lsn = ends.get(usize::from(shard)).map_or(1, |e| e.1);
                let standby = greet(&about, to, PATIENCE);
                let last = standby.filter(|g| g.status == 0 && (2..=next_lsn).contains(&g.next_lsn));
                Probe { next_lsn, standby, here: last.and_then(|g| crc_of(&about, g.next_lsn - 1)) }
            };
            compared(&(0..shards).map(probe).collect::<Vec<_>>());
        }
        links.as_mut().map_or(Ok(()), Generation::store)?;
        let links = share(links, cfg)?;
        if entering {
            node::enter_standby(dir)?;
        }
        if !legacy {
            sb.track_role();
        }
        match block {
            Some(b) => sb.hold(b, shards),
            None if verified.is_some() => sb.lease_authority = leases.authority(),
            None => {}
        }
        space::restore(dir)?;
        if let Some(r) = rebind {
            if verified == Some(r.old) {
                node::write_authority(dir, r.new)?;
            }
            eprintln!("snc: lease authority rebound to {:016x}", r.new);
        }
        let (orders, asked) = channel();
        let line = line(orders);
        let block = block.unwrap_or(Block { lo: sb.lease_lo, hi: sb.lease_hi, authority: sb.lease_authority });
        space::write(dir, &mut sb)?;
        // Only now is the superblock that names the checkpoint surely on disk.
        left.iter().try_for_each(|&s| wal::remove_stream(dir, s))?;
        // A dropped group above the checkpoint: no copy made from here may need the log across it (AFR-R-33).
        let hole = ends.iter().zip(&m.start_lsn).any(|(end, start)| end.0 >= *start);
        let mut start_lsn = m.start_lsn;
        if remapped {
            // An object may have come from a stream that goes, and its later records are elsewhere: rule L could not
            // tell a record from before that, should the removal be cut short.
            (shards..was).try_for_each(|s| {
                wal::reclaim(dir, s, &sb.uuid, start_lsn[usize::from(s)], (u64::MAX, 0), true).map(drop)
            })?;
            recovered = redistribute(recovered, shards);
            start_lsn.resize(shards.into(), 1);
            (was..shards).try_for_each(|s| fs::create_dir(wal::stream_dir(dir, s)))?;
            wal::sync_dir(&dir.join("wal"))?;
        }
        let progress = Arc::new(Progress::new(&start_lsn, cfg.ckpt.sync_tokens, home.as_ref()));
        progress.seeds.open(sb);
        progress.is(sb.term, standby, (block.lo, block.hi));
        progress.lineage.store(sb.lease_authority, Relaxed);
        progress.record.asked.store(cfg.replica.as_ref().is_some_and(|r| r.witnessed), Relaxed);
        if let Some(took) = before_serving {
            progress.count_first(took);
        }
        if replica.is_some() || taking_over {
            // What the last run of this primary let its standby serve may last that long.
            thread::sleep(Duration::from_nanos(LEASE).saturating_sub(began.elapsed()));
        }
        let shard = |(s, (mut objects, end)): (u16, Recovered)| {
            // What it recovered is durable, and a standby is not asked for it, as in C++.
            objects.values_mut().for_each(|o| o.last_lsn = 0);
            let payload_bytes = objects.values().map(|o: &Object| o.payload.len() as u64).sum();
            let mut index = Index::default();
            let mut open = IdMap::default();
            for (id, o) in &objects {
                index.insert(o.key(), *id);
                if !standby && !o.unfinished().is_empty() {
                    open.insert(*id, ());
                }
            }
            // C++ has every account look, so it counts them all; a standby's do not.
            let accounts = objects.values().filter(|o| !standby && o.type_id == crate::account::TYPE_ID).count();
            let resumed = accounts.saturating_sub(open.len()) as u64;
            let mut wal = Writer::open(dir, s, sb.uuid, end.next_lsn, cfg.segment_bytes, notify(s))?;
            wal.last_crc = end.last_crc;
            let mut shard = Shard {
                id: s,
                shards,
                objects: objects.into_iter().collect(),
                index,
                tombstones: VecDeque::new(),
                newest: IdMap::default(),
                follow_ups: FollowUps::new(s, shards, cfg.intake.window, home.clone()),
                stats: Stats { payload_bytes, resumed, ..Stats::default() },
                open,
                resuming: Vec::new(),
                resume: false,
                adopting: false,
                minter: Minter::new(block.lo + u64::from(s)),
                block,
                term: sb.term,
                map_epoch: epoch,
                wal: Some(wal),
                admission: cfg.admission,
                intake: cfg.intake,
                torn_tails: end.torn_tails,
                ckpt: cfg.ckpt,
                part: None,
                parts: PartGauges::new(&cfg.ckpt, first.then_some(u64::from(s) + 1)),
                progress: progress.clone(),
                line: Some(line.clone()),
                standby,
                recovered: end.next_lsn - 1,
                pair: None,
                max_lease: end.max_lease,
                receiver: None,
                _lock: Some(lock.clone()),
                home: home.clone(),
                states: BTreeMap::new(),
                staging: BTreeMap::new(),
                tokens: 0,
                lacking: BTreeMap::new(),
                abroad: NodeLinks::new(cfg.xnode, links.clone()),
                unshipped: (0, 0),
                paused: false,
                odd: false,
            };
            shard.find_states();
            shard.activate();
            if !standby {
                shard.resume_all();
            }
            if let Some(to) = replica {
                shard.replicate(to.clone())?;
            }
            Ok(shard)
        };
        let mut all = (0..).zip(recovered).map(shard).collect::<Result<Vec<_>, OpenError>>()?;
        let mut checkpointer = Checkpointer::new(dir, sb, (shards, epoch), lock, (progress, line.clone()));
        checkpointer.asked = Some(asked);
        checkpointer.halt = cfg.halt;
        // A seed goes too: its images are of LSNs that this log does not have yet.
        if hole || remapped || seeded {
            let from = Instant::now();
            checkpointer.take_from(&mut all);
            before_serving = Some(from.elapsed());
        }
        // Only now does nothing need them.
        (shards..was).try_for_each(|s| wal::remove_stream(dir, s))?;
        if let Some(at) = cfg.seeds {
            seed::serve(at, dir, line, all[0].progress.clone())?;
        }
        if taking_over {
            // What it holds may lack the end of its primary's log, and with it the seal of a slot that is on its way.
            if let (Some(ask), Some(h)) = (ask, &mut home) {
                let p = ask().ok_or_else(|| {
                    let why = "start barrier: the control plane stopped answering before this node could serve";
                    OpenError::Unsupported(why.into())
                })?;
                let (newer, leaving) = (h.adopt(&p), p.leaving(h.group));
                if newer {
                    all.iter_mut().for_each(|s| s.set_map(h.map.clone()));
                    all.iter_mut().for_each(Shard::map_changed);
                }
                for s in &mut all {
                    if let Some(m) = &leaving {
                        s.reseal(m);
                    }
                    s.commit();
                }
            }
            if let Some(halt) = cfg.halt {
                halt.here();
            }
            node::write_role(dir, false)?;
            if legacy {
                checkpointer.sb.track_role();
                space::write(dir, &mut checkpointer.sb)?;
            }
            eprintln!("snc: start barrier done: serving as a primary");
        }
        checkpointer.first = before_serving;
        checkpointer.remapped = remapped;
        Ok((checkpointer, all))
    }

    /// Shards that keep nothing on disk. Each start takes a fresh block, so an ID from an earlier one is not found.
    pub fn in_memory(leases: &Leases, shards: u16, cfg: &Config) -> Result<Vec<Shard>, OpenError> {
        let (ckpt, intake) = (cfg.ckpt, cfg.intake);
        let links = match &cfg.cluster {
            Some(_) => Generation::open(&cfg.links, None, true)?,
            None => None,
        };
        let mut links = links;
        links.as_mut().map_or(Ok(()), Generation::store)?;
        let links = share(links, cfg)?;
        let progress = Arc::new(Progress::new(&vec![0; shards.into()], ckpt.sync_tokens, cfg.cluster.as_ref()));
        let block = leases.take(shards.into(), &Superblock::new([0; 16]))?;
        progress.is(0, false, (block.lo, block.hi));
        let shard = |id: u16| Shard {
            id,
            shards,
            objects: Table::from_iter([]),
            index: Index::default(),
            tombstones: VecDeque::new(),
            newest: IdMap::default(),
            follow_ups: FollowUps::new(id, shards, intake.window, cfg.cluster.clone()),
            open: IdMap::default(),
            resuming: Vec::new(),
            resume: false,
            adopting: false,
            minter: Minter::new(block.lo + u64::from(id)),
            block,
            term: 0,
            map_epoch: 1,
            wal: None,
            admission: Admission::default(), // nothing ever waits
            intake,
            stats: Stats::default(),
            torn_tails: 0,
            ckpt,
            part: None,
            parts: PartGauges::new(&ckpt, None),
            progress: progress.clone(),
            line: None,
            standby: false,
            recovered: 0,
            pair: None,
            max_lease: 0,
            receiver: None,
            _lock: None,
            home: cfg.cluster.clone(),
            states: BTreeMap::new(),
            staging: BTreeMap::new(),
            tokens: 0,
            lacking: BTreeMap::new(),
            abroad: NodeLinks::new(cfg.xnode, links.clone()),
            unshipped: (0, 0),
            paused: false,
            odd: false,
        };
        Ok((0..shards).map(shard).collect())
    }

    /// How far answers may go: on this disk, and on the standby's too if an OK stands for both. 0 in memory.
    pub fn durable_lsn(&self) -> u64 {
        if self.wal.is_some() { self.safe() } else { 0 }
    }

    fn durable(&self, lsn: u64) -> bool {
        lsn <= self.safe()
    }

    /// What nothing need wait for: in memory, everything.
    fn safe(&self) -> u64 {
        let here = self.wal.as_ref().map_or(u64::MAX, Writer::durable_lsn);
        self.pair.as_ref().filter(|p| p.holds()).map_or(here, |p| here.min(p.link.acked()))
    }

    pub fn term(&self) -> u64 {
        self.term
    }

    pub fn map_epoch(&self) -> u32 {
        self.map_epoch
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

    /// Every record logged so far is on this disk before this returns.
    pub fn commit(&mut self) -> u64 {
        if let Some(w) = &mut self.wal {
            w.flush();
        }
        self.drop_tombstones();
        self.durable_lsn()
    }

    /// Group commit without waiting: takes in the flush that finished and starts the next when it is due, once the
    /// oldest record is `group` old. A primary sends that to its standby at once. Whether the standby had anything.
    pub fn poll_commit(&mut self, group: Duration) -> bool {
        if let Some(w) = &mut self.wal {
            w.poll(group);
        }
        self.ship();
        let mut did = false;
        if let (Some(p), Some(w)) = (&mut self.pair, &self.wal) {
            did = p.poll(w.durable_lsn(), &self.progress, self.id);
            let keep = p.link.wants_from().unwrap_or(u64::MAX);
            self.progress.keep[usize::from(self.id)].store(keep, Relaxed);
            self.progress.held[usize::from(self.id)].store(p.link.held(), Relaxed);
        }
        self.drop_tombstones();
        did
    }

    /// Gives the link the records of the flushes that began.
    fn ship(&mut self) {
        if let (Some(p), Some(all)) = (&mut self.pair, self.wal.as_mut().and_then(|w| w.begun.as_mut())) {
            all.drain(..).for_each(|c| p.link.flushed(c));
        }
    }

    /// Has a primary's shard keep a standby from now on.
    fn replicate(&mut self, to: Replica) -> io::Result<()> {
        let wal = self.wal.as_mut().expect("a space on disk");
        wal.begun = Some(Vec::new());
        let next = wal.next_lsn();
        self.progress.unproven.fetch_add(1, Relaxed);
        self.progress.keep[usize::from(self.id)].store(1, Relaxed);
        let (sync, witnessed, patience) = (to.sync, to.witnessed, to.timeout.as_nanos() as u64);
        let link = Link::new(self.about(), to, next)?;
        self.pair = Some(Standby {
            link,
            sync,
            alone: false,
            patience,
            blocked: false,
            witnessed,
            paired: false,
            proven: false,
        });
        Ok(())
    }

    /// None without a standby.
    pub fn pair(&self) -> Option<PairStats> {
        let (p, w) = (self.pair.as_ref()?, self.wal.as_ref()?);
        let (both, serves) = (p.paired && p.link.keeps_up(), self.authorized());
        Some(PairStats {
            live: p.link.live(),
            alone: p.alone,
            both: serves && p.holds() && both,
            waits: !serves || (p.holds() && !both),
            blocked: p.blocked,
            ready: !p.blocked && p.link.holds(w.durable_lsn()) && boot_ns() < p.link.lease_until(),
            regressed: p.link.regressed(),
            lost: p.link.lost(),
            shipped: p.link.shipped(),
            kept_bytes: p.link.kept_bytes(),
            unacked: w.durable_lsn().saturating_sub(p.link.acked()),
        })
    }

    /// Another primary has replaced this one, so nothing more is served.
    pub fn fenced(&self) -> bool {
        self.progress.fenced.load(Acquire)
    }

    /// A primary stops only once a standby that is there has everything.
    pub fn standby_has_all(&self) -> bool {
        self.pair.as_ref().is_none_or(|p| !p.link.live() || p.link.acked() + 1 >= self.log_end().0)
    }

    /// Begins this shard's part of a checkpoint; `step_checkpoint` writes it, and `done` gets it once it is on disk.
    pub fn begin_checkpoint(&mut self, at: &Place, done: Sender<Done>) {
        let began = now_ns();
        let log = self.wal.as_ref().expect("a space on disk");
        if self.standby {
            self.progress.lease_seen.fetch_max(self.max_lease, Relaxed);
        }
        let ids = self.objects.iter().filter(|(_, o)| !o.deleted).map(|(id, _)| *id).collect();
        let about = (&self.ckpt, &mut self.parts, log.stats().flush_ewma_us as u64);
        self.part = Some(PartWriter::new(at, (self.id, log.next_lsn()), ids, began, about, done));
    }

    pub fn checkpointing(&self) -> bool {
        self.part.is_some()
    }

    /// Does a little of the checkpoint under way, never waiting for the disk. Whether there was anything to do.
    pub fn step_checkpoint(&mut self) -> bool {
        let (Some(p), Some(log)) = (&mut self.part, &self.wal) else { return false };
        let (did, over) = p.step(
            &self.objects,
            self.follow_ups.counts().now,
            log,
            &self.ckpt,
            &mut self.parts,
            &self.progress.tokens,
        );
        if over {
            self.part = None;
        }
        did
    }

    /// It serves no one: it is a standby, or was replaced by one.
    pub fn is_standby(&self) -> bool {
        self.standby || self.fenced()
    }

    fn about(&self) -> About {
        About {
            uuid: self.space_uuid(),
            shard: self.id,
            shards: self.shards,
            slot_crc: slot_crc(self.shards, self.map_epoch),
            term: self.term,
            line: self.line.clone().expect("a space on disk"),
        }
    }

    /// Has a standby's shard take its primary's records on this socket, with `poll_link`. `reads`: how long each leave to
    /// serve reads is that it asks for; 0: it serves none.
    pub fn listen(&mut self, on: TcpListener, reads: Duration) -> io::Result<()> {
        self.receiver = Some(Receiver::new(on, self.about(), reads.as_nanos() as u64)?);
        Ok(())
    }

    /// Whether a primary may serve now. With witnesses, it may once they name it, and then only while no other primary
    /// can: a standby lets it, or they hold NOT READY (docs/AFR_PRIMARY_LEASE_DESIGN.md 5.1).
    pub fn authorized(&self) -> bool {
        let Some(p) = self.pair.as_ref().filter(|p| p.witnessed) else { return true };
        let held = &self.progress.record;
        held.is_named(self.term) && (held.is_alone(self.term) || boot_ns() < p.link.lease_until())
    }

    /// It takes no request at all. `exec`: one that may turn out to be a read, which a standby may have leave for.
    pub fn closed(&self, exec: bool) -> bool {
        self.fenced() || (self.standby && !(exec && self.receiver.as_ref().is_some_and(Receiver::reads)))
    }

    /// What a node that may not serve a client's request answers it.
    pub fn refuses(&self, read: bool) -> Option<Status> {
        let r = self.receiver.as_ref().filter(|r| read && r.reads() && self.standby);
        match r {
            _ if !self.is_standby() => (!self.authorized()).then_some(Status::Stale),
            None => Some(Status::Standby),
            Some(r) => (!r.may_read()).then_some(Status::Stale),
        }
    }

    pub(crate) fn adopt_term(&mut self, term: u64) {
        self.term = term;
        self.receiver.iter_mut().for_each(|r| r.adopt(term));
    }

    /// A standby takes nothing more from its primary, and tells it so.
    pub(crate) fn leave_primary(&mut self, term: u64) {
        self.receiver.iter_mut().for_each(|r| r.fence(term));
    }

    /// Everything it has is on its disk.
    pub(crate) fn settled(&self) -> bool {
        self.wal.as_ref().is_none_or(|w| w.durable_lsn() + 1 >= w.next_lsn())
    }

    /// Until when this standby lets its primary serve.
    pub(crate) fn granted(&self) -> u64 {
        self.receiver.as_ref().map_or(0, Receiver::granted)
    }

    pub(crate) fn max_lease(&self) -> u64 {
        self.max_lease
    }

    /// From now on it logs as the primary of `term` does. It still answers no client.
    pub(crate) fn lead(&mut self, term: u64, block: Block, to: Option<Replica>) {
        (self.term, self.block) = (term, block);
        self.minter = Minter::new(block.lo + u64::from(self.id));
        self.recovered = self.log_end().0 - 1;
        // As after a start: what it has is durable, and its own standby is not asked for it.
        self.objects.values_mut().for_each(|o| o.last_lsn = 0);
        if let Some(to) = to {
            self.replicate(to).unwrap_or_else(|e| wal::fatal("the replication link", e));
        }
    }

    /// `lead`, on every shard, came before.
    pub(crate) fn serve(&mut self) {
        self.standby = false;
        let accounts = self.objects.iter().filter(|(_, o)| o.type_id == crate::account::TYPE_ID);
        let (open, done): (Vec<_>, Vec<_>) = accounts.partition(|(_, o)| !o.unfinished().is_empty());
        self.open = open.into_iter().map(|(id, _)| (*id, ())).collect();
        self.stats.resumed += done.len() as u64;
        self.judge_map();
        self.resume_all();
    }

    /// Takes in what a standby's primary sent and answers it. Whether there was anything to do.
    pub fn poll_link(&mut self) -> bool {
        let Some(mut r) = self.receiver.take() else { return false };
        let did = r.poll(self);
        self.receiver = Some(r);
        did
    }

    /// Goes on with the links to other groups. `waits`: the record that the oldest answer waits for. Whether there was
    /// anything to do.
    pub fn poll_node_links(&mut self, waits: Option<u64>) -> bool {
        let Some(home) = &self.home else { return false };
        if self.standby {
            return false;
        }
        if self.progress.fenced.load(Acquire) {
            let left = self.abroad.leave();
            if left {
                self.follow_ups.purge(None);
            }
            return left;
        }
        let now = now_ns();
        let blocked = self.pair.as_ref().is_some_and(|p| {
            let here = self.wal.as_ref().map_or(0, |w| w.durable_lsn());
            let first = waits.filter(|&lsn| lsn <= here).unwrap_or(0);
            if first != self.unshipped.0 {
                self.unshipped = (first, now);
            }
            p.holds() && (!p.link.live() || (first != 0 && now - self.unshipped.1 >= self.abroad.times().dead))
        });
        let mut did = self.abroad.block(blocked, home, self.id, now);
        if did && self.abroad.links().is_none() {
            self.follow_ups.purge(None);
        }
        let (most, here) = (self.intake.from_links, self.follow_ups.counts().from_links);
        let paused = most != 0 && here > if self.paused { most / 2 } else { most - 1 };
        self.stats.link_pauses += u64::from(paused && !self.paused);
        self.paused = paused;
        let room = if most == 0 { u64::MAX >> 1 } else { most.saturating_sub(here) };
        let mut got = Vec::new();
        did |= self.abroad.poll(paused, room, now, &mut got);
        for e in got {
            match e {
                Event::Arrived(tag, d, counted) => {
                    if d.epoch > home.map.epoch as u32 {
                        self.progress.epoch_seen.fetch_max(d.epoch.into(), Relaxed);
                    }
                    self.follow_ups.land(tag, d, counted);
                }
                Event::Gone(tag) => self.follow_ups.purge(Some(tag)),
            }
        }
        if self.abroad.links().is_some_and(Links::resume) {
            // What was sent before the link came up may be lost.
            self.resume_all();
            did = true;
        }
        did |= self.follow_ups.ship(self.abroad.links(), now);
        self.abroad.flush(now) || did
    }

    pub fn link_gauges(&self) -> LinkGauges {
        self.abroad.gauges(self.follow_ups.lost())
    }

    /// None but on a standby.
    pub fn link(&self) -> Option<LinkStats> {
        self.receiver.as_ref().map(Receiver::stats)
    }

    /// Readable once there is something to do for the other copy.
    pub fn link_fds(&self) -> [Option<i32>; 3] {
        let pair = self.pair.as_ref().map(|p| p.link.epoll().fd());
        [pair, self.receiver.as_ref().map(|r| r.epoll().fd()), self.abroad.fd()]
    }

    /// The longest that may wait although nothing arrives.
    pub fn link_quiet(&self) -> Option<Duration> {
        let here = [self.receiver.as_ref().and_then(Receiver::quiet), self.abroad.quiet(now_ns())];
        let here = here.into_iter().flatten().min();
        let Some(p) = &self.pair else { return here };
        let overdue = p.blocked && p.witnessed;
        let away = p.link.down_since().filter(|_| p.holds() && !p.link.live() && !overdue && p.patience != 0);
        let left =
            away.map(|t| Duration::from_nanos((t + p.patience).max(p.link.lent_until()).saturating_sub(boot_ns())));
        [here, left, p.link.quiet()].into_iter().flatten().min()
    }

    /// The next LSN, and the checksum of the record before it.
    pub(crate) fn log_end(&self) -> (u64, u32) {
        self.wal.as_ref().map_or((1, 0), |w| (w.next_lsn(), w.last_crc))
    }

    /// A standby reads no more until the disk took some of what waits here (S4-2).
    pub(crate) fn log_full(&self) -> bool {
        self.wal.as_ref().is_some_and(|w| w.active_bytes() as u64 >= self.admission.wal_buffer_bytes)
    }

    /// Logs one atomic group of a primary byte for byte and applies it; if there is anything wrong with it, none of it.
    pub(crate) fn install(&mut self, group: &[u8]) -> Result<(), String> {
        let bad = || "bad record from primary".to_string();
        let (first, _) = self.log_end();
        let mut records = Vec::with_capacity(4);
        let mut rest = group;
        while !rest.is_empty() {
            let size = wal::whole(rest).ok_or_else(bad)?;
            let lsn = first + records.len() as u64;
            if le64(&rest[8..]) != lsn {
                return Err(bad());
            }
            let (r, _) = wal::decode(rest).filter(|(r, _)| r.rec_type != RecType::Image).ok_or_else(bad)?;
            ckpt::check_owner(r.id, self.id, self.shards).map_err(|e| match e {
                OpenError::Unsupported(m) | OpenError::Storage(m) => m,
                e => format!("{e:?}"),
            })?;
            if r.rec_type != RecType::Delete && check(&r).is_err() {
                eprintln!("snc recovery: invalid object image for {} (type {})", r.id, r.type_id);
                std::process::abort();
            }
            records.push(r);
            rest = &rest[size..];
        }
        let crc = u32::from_le_bytes(
            group[group.len() - wal::record_size(records.last().unwrap().payload.len())..][..4].try_into().unwrap(),
        );
        self.wal.as_mut().expect("a standby has a log").append_group(group, records.len() as u64, crc);
        for r in &records {
            self.apply(r);
        }
        Ok(())
    }

    fn apply(&mut self, r: &Record) {
        self.max_lease = self.max_lease.max(r.id.lease());
        let old = self.objects.get(&r.id);
        if old.is_some_and(|o| o.version >= r.version) {
            return;
        }
        let new = (r.rec_type != RecType::Delete).then(|| Object::from(r));
        let (was, is) = (old.map_or(&[][..], Object::key), new.as_ref().map_or(&[][..], Object::key));
        if was != is {
            self.index.remove(was, r.id, 0);
            self.index.insert(is, r.id);
        }
        self.stats.payload_bytes -= old.map_or(0, |o| o.payload.len() as u64);
        self.stats.payload_bytes += r.payload.len() as u64;
        match new {
            Some(o) => self.objects.insert(r.id, o),
            None => self.objects.remove(&r.id),
        };
        if r.type_id == slot::TYPE_ID {
            let slot = slot::SlotState::decode(r.payload).slot;
            self.states.insert(slot, r.id);
            self.judge(slot);
        }
    }

    pub fn intake_gauges(&self) -> IntakeGauges {
        let (c, s, on) = (self.follow_ups.counts(), &self.stats, u64::from(self.intake.on));
        IntakeGauges {
            emits_now: c.now,
            emits_peak: c.peak,
            intake_wal_gate: if self.wal.is_some() { on } else { 0 },
            intake_wal_cap_bytes: self.follow_up_cap(),
            intake_need_bytes: Self::follow_up_need(),
            intake_window: self.intake.window,
            intake_exchange_gate: on,
            intake_exchange_budget: on * self.intake.budget,
            intake_owner_gate: on,
            intake_link_hold_max: self.intake.from_links,
            intake_gate_open: self.takes_follow_ups().into(),
            intake_gated: s.gated,
            intake_refused_exchange: s.refused_exchange,
            intake_refused_owner: s.refused_owner,
            intake_exchanges_live: self.follow_ups.live(),
            intake_exchanges_live_peak: c.live_peak,
            intake_exchanges_started: c.started,
            intake_exchanges_ended: c.ended,
            intake_staged_now: c.staged,
            intake_staged_peak: c.staged_peak,
            intake_window_outstanding: c.there,
            intake_window_waits: c.window_waits,
            intake_link_held_now: c.from_links,
            intake_link_held_peak: c.from_links_peak,
            intake_link_paused: self.paused.into(),
            intake_link_pauses: s.link_pauses,
            intake_resume_active: (!self.resuming.is_empty()).into(),
            intake_resume_owed: self.resume.into(),
            intake_resume_passes: s.resume_passes,
            intake_resume_triggers: s.resume_triggers,
            intake_resume_coalesced: s.resume_coalesced,
            intake_resume_objects: s.resumed,
        }
    }

    pub fn follow_ups(&self) -> &FollowUps {
        &self.follow_ups
    }

    pub fn part_gauges(&self) -> &PartGauges {
        &self.parts
    }

    /// Of the whole node.
    pub fn progress(&self) -> &Arc<Progress> {
        &self.progress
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
            if self.objects.get(&id).is_some_and(|o| o.deleted) {
                self.objects.remove(&id);
            }
            self.tombstones.pop_front();
            self.unhold(WAITER);
        }
        self.index.settle(self.durable_lsn());
        self.follow_ups.settle(self.safe());
    }

    /// The reply, once it may be sent. Until then it counts as waiting, so keep what comes back.
    pub fn ready(&mut self, mut p: Pending) -> Result<Reply, Pending> {
        let cost = p.cost();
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

    /// The answer to what waited for a standby that has replaced this primary: only that one knows.
    pub fn fence_off(&mut self, p: Pending) -> Reply {
        if p.held {
            self.unhold(p.cost());
        }
        let id = if p.create { ObjectId::NULL } else { p.reply.id };
        self.reply(Status::Fenced, id, 0, 0).reply
    }

    /// Without a standby.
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

    /// Up to `max` objects of this shard with that key in the index, as the answer's result. It waits for every change
    /// it reflects (AFR-R-36). `away`: they go to another shard.
    pub fn lookup(&mut self, index_id: u32, key: &[u8], max: usize, away: bool) -> Pending {
        if !is_index(index_id) || key.len() > MAX_KEY {
            return self.reply(Status::BadArgs, ObjectId::NULL, 0, 0);
        }
        let (ids, mut wait) = self.index.find(key);
        let mut found = Vec::new();
        for id in ids {
            wait = wait.max(self.state_lsn(id.slot()));
            if !self.serves(*id) {
                continue;
            }
            if found.len() >= 16 * max {
                break;
            }
            wait = wait.max(self.objects.get(id).expect("the index names what is here").last_lsn);
            found.extend_from_slice(&id.to_bytes());
        }
        let mut p = self.reply(Status::Ok, ObjectId::NULL, 0, wait);
        (p.reply.result, p.away) = (found, away);
        if !self.durable(wait) && !self.admit(0, p.cost()) {
            return self.reply(Status::Overloaded, ObjectId::NULL, 0, 0);
        }
        p
    }

    pub fn index_pending(&self) -> usize {
        self.index.pending()
    }

    /// Counts what a lookup in several shards keeps until it is answered; false: there is no room.
    pub fn keep(&mut self, bytes: u64) -> bool {
        let held = self.stats.waiter_bytes;
        if self.wal.is_some() && held != 0 && held + bytes > self.admission.waiter_bytes {
            self.stats.refused_waiter += 1;
            return false;
        }
        self.stats.waiter_bytes += bytes;
        self.stats.waiter_bytes_peak = self.stats.waiter_bytes_peak.max(self.stats.waiter_bytes);
        true
    }

    pub fn let_go(&mut self, bytes: u64) {
        self.stats.waiter_bytes -= bytes;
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
            reply: Reply { status, app_code: 0, version, durable: false, replayed: false, id, result: Vec::new() },
            wait_lsn,
            held: false,
            away: false,
            create: false,
        }
    }

    /// `p` carries `BadArgs`; an application rejection turns it into `App`.
    fn rejected(rej: Reject, mut p: Pending) -> Pending {
        match rej {
            Reject::BadArgs => {}
            Reject::TooLarge => p.reply.status = Status::TooLarge,
            Reject::App(code) => (p.reply.status, p.reply.app_code) = (Status::App, code),
        }
        p
    }

    /// A reply produced after the lookup reveals what the lookup saw, so by default it waits for the
    /// object's last write whatever its status (R-U7-1); `lazy` requests answer at once (R-U7-5).
    fn observed(&self, status: Status, id: ObjectId, version: u64, lsn: u64, lazy: bool) -> Pending {
        let mut p = self.reply(status, id, version, if lazy { 0 } else { lsn });
        // LSN 0: recovered, or never there.
        p.reply.durable = (lsn != 0 || status != Status::NotFound) && self.durable(lsn);
        p
    }

    /// Loads the objects into the cache: together, as each is a miss of its own when it is run.
    pub fn prefetch(&self, ids: impl Iterator<Item = ObjectId> + Clone) {
        for id in ids.clone() {
            black_box(self.objects.get(&id).is_some());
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

    pub fn home(&self) -> Option<&Home> {
        self.home.as_ref()
    }

    /// A newer map: which slots this node serves from now on, and where its follow-ups go. `map_changed`, once every shard
    /// of the node has it.
    pub fn set_map(&mut self, map: Arc<Map>) {
        self.progress.epoch.store(map.epoch, Relaxed);
        self.home.iter_mut().for_each(|h| h.map = map.clone());
        self.abroad.links().into_iter().for_each(|l| l.set_epoch(map.epoch));
        self.adopting = true;
        self.judge_map();
        self.follow_ups.set_map(&map);
    }

    /// What went by the old map may have found nobody, so it is sent again.
    pub fn map_changed(&mut self) {
        self.adopting = false;
        if !self.standby && !self.fenced() {
            self.resume_all();
        }
    }

    /// Every object here sends again what it has unfinished.
    fn resume_all(&mut self) {
        self.stats.resume_triggers += 1;
        if self.resuming.is_empty() {
            self.start_pass();
        } else {
            self.resume = true;
            self.stats.resume_coalesced += 1;
        }
    }

    fn start_pass(&mut self) {
        self.resume = false;
        self.stats.resume_passes += 1;
        self.resuming.extend(self.open.keys());
    }

    /// What `id` has unfinished has changed.
    fn reopen(&mut self, id: ObjectId) {
        if self.objects.get(&id).is_some_and(|o| !o.deleted && !o.unfinished().is_empty()) {
            self.open.insert(id, ());
        } else {
            self.open.remove(&id);
        }
    }

    /// Whether `id` belongs to another group.
    pub fn foreign(&self, id: ObjectId) -> bool {
        self.home.as_ref().is_some_and(|h| !h.owns(id.slot()))
    }

    pub fn serves(&self, id: ObjectId) -> bool {
        self.serves_slot(id.slot())
    }

    fn serves_slot(&self, slot: u16) -> bool {
        self.home.as_ref().is_none_or(|h| h.serves(slot))
    }

    /// The refusal of a request for an object that this node does not serve; `create`: near it.
    pub fn moved(&self, id: ObjectId, create: bool) -> Pending {
        self.not_served(id.slot(), if create { ObjectId::NULL } else { id })
    }

    fn not_served(&self, slot: u16, id: ObjectId) -> Pending {
        let h = self.home.as_ref().expect("only in a cluster");
        let mut p = self.reply(if h.owns(slot) { Status::Migrating } else { Status::Moved }, id, 0, 0);
        p.reply.result = h.moved(slot, self.leaves_to(slot));
        p
    }

    /// An ID to create an object with; `here`: in this shard. None: every slot it could be in has gone to other groups.
    pub fn new_id(&mut self, here: bool) -> Option<ObjectId> {
        self.mint(|s, slot| if here { s.fits(slot) } else { s.serves_slot(slot) })
    }

    /// The refusal when there is none: another shard may have one. Else this group will, if a slot of its own is not served
    /// yet, or another group has: that is the answer `moved` gives for such a slot.
    pub fn no_slots(&self) -> Pending {
        if (0..SLOTS as u16).any(|slot| self.serves_slot(slot)) {
            return self.reply(Status::NotOwner, ObjectId::NULL, 0, 0);
        }
        let own = |slot: &u16| self.home.as_ref().is_some_and(|h| h.owns(*slot));
        self.not_served((0..SLOTS as u16).find(own).unwrap_or(0), ObjectId::NULL)
    }

    /// Whether an object of this shard can be created in the slot.
    fn fits(&self, slot: u16) -> bool {
        slot % self.shards == self.id && self.serves_slot(slot)
    }

    /// An ID no object ever had, in a slot that is wanted; None: none is. The entry shard mints, and skips the others
    /// (spec section 1).
    pub fn mint(&mut self, want: impl Fn(&Shard, u16) -> bool) -> Option<ObjectId> {
        loop {
            for _ in 0..SLOTS {
                let id = self.minter.next();
                if want(self, id.slot()) {
                    return Some(id);
                }
            }
            if !(0..SLOTS as u16).any(|s| want(self, s)) {
                return None;
            }
        }
    }

    fn session(&self, id: ObjectId) -> Option<Session> {
        self.objects
            .get(&id)
            .filter(|o| !o.deleted && o.type_id == session::TYPE_ID)
            .and_then(|o| Session::decode(&o.payload))
    }

    /// The answer to a request whose number the session is past, or that no session here can number; None: it is new.
    /// `id`: what a refusal names.
    fn replay(&mut self, seq: Seq, request: u64, id: ObjectId) -> Option<Pending> {
        if seq.n == 0 {
            return Some(self.reply(Status::BadArgs, id, 0, 0));
        }
        let Some(s) = self.session(seq.session) else {
            return Some(self.reply(Status::SessionExpired, id, 0, 0));
        };
        if seq.n > s.last {
            return None;
        }
        let mut lsn = self.objects.get(&seq.session).expect("it has a session").last_lsn;
        if lsn == 0 {
            lsn = self.recovered;
        }
        let nowhere =
            lsn == 0 && self.pair.as_ref().is_some_and(Standby::holds) && self.progress.unproven.load(Acquire) != 0;
        let mut p = if seq.n < s.last {
            self.reply(Status::ReplayedOld, id, 0, lsn)
        } else if s.request.is_some_and(|r| r != request) {
            self.reply(Status::BadArgs, id, 0, lsn) // the number was another request's: this one never ran
        } else {
            self.reply(Status::Ok, s.id, s.version, lsn)
        };
        p.reply.replayed = seq.n < s.last || p.reply.status == Status::Ok;
        p.reply.durable = self.durable(lsn);
        // One from the log of another shard, before their number changed, has no place in this log to wait for.
        if nowhere || (!p.reply.durable && !self.admit(0, WAITER)) {
            self.stats.refused_replay += u64::from(p.reply.replayed);
            p.reply.status = Status::Overloaded;
            (p.reply.id, p.reply.version, p.reply.durable, p.wait_lsn) = (id, 0, false, 0);
        }
        Some(p)
    }

    /// The answer to a numbered request that ran before, also when nothing new may run. `what`: the operation, or the type
    /// to create.
    pub fn repeat(
        &mut self,
        seq: Seq,
        create: bool,
        what: u32,
        target: ObjectId,
        expected_version: u64,
        args: &[u8],
    ) -> Option<Pending> {
        let request = request_hash(create, what, target, expected_version, args);
        self.replay(seq, request, if create { ObjectId::NULL } else { target })
    }

    /// Logs that the session's last request is this one, in one atomic group with the `rest` bytes that follow. A
    /// flush takes a group whole, so once this record is durable all of it is.
    fn remember(&mut self, seq: Seq, request: u64, id: ObjectId, version: u64, rest: usize) {
        let o = self.objects.get_mut(&seq.session).expect("found by replay");
        o.version += 1;
        o.payload.copy_from_slice(
            &Session { request: Some(request), last: seq.n, id, version, touched: session::now_s() }.encode(),
        );
        o.log(&mut self.wal, RecType::Update, seq.session, rest);
    }

    /// OPEN: a new session, whose ID the answer names.
    pub fn open_session(&mut self) -> Pending {
        if !self.admit(wal::record_size(session::SIZE), WAITER) {
            return self.reply(Status::Overloaded, ObjectId::NULL, 0, 0);
        }
        // It stays with the shard when its slot goes to another group, so where every slot has gone any of them does.
        let id = self.new_id(true).or_else(|| self.mint(|s, slot| slot % s.shards == s.id)).expect("its own slots");
        let payload = Session { touched: session::now_s(), ..Session::default() }.encode().to_vec();
        self.insert(id, session::TYPE_ID, session::TYPE.schema_ver, payload)
    }

    /// Before a checkpoint: lets go of the sessions nobody used for `ttl_s`.
    pub fn expire_sessions(&mut self, now_s: u32, ttl_s: u32) {
        if self.is_standby() {
            return; // its primary decides
        }
        let old = |o: &Object| {
            let p = o.payload.last_chunk().filter(|_| !o.deleted && o.type_id == session::TYPE_ID);
            p.is_some_and(|&t| u64::from(u32::from_le_bytes(t)) + u64::from(ttl_s) < now_s.into())
        };
        let gone: Vec<_> = self.objects.iter().filter(|(_, o)| old(o)).map(|(id, _)| *id).collect();
        for id in gone {
            self.bury(id);
        }
        let mut newest = std::mem::take(&mut self.newest);
        newest.retain(|&id, _| self.session(id).is_some());
        self.newest = newest;
    }

    /// False: a newer connection than `conn` has used the session, so what this one sends is a late copy.
    pub fn newest_connection(&mut self, session: ObjectId, conn: u64) -> bool {
        if self.session(session).is_none() {
            return true;
        }
        let newest = self.newest.entry(session).or_insert(conn);
        *newest = conn.max(*newest);
        *newest == conn
    }

    /// A request of `session` on `conn` was refused because this node may not serve. Were a later one to run, the
    /// refused one, sent again, would read as one that ran.
    pub fn refuse_later(&mut self, session: ObjectId, conn: u64) {
        if let Some(newest) = self.newest.get_mut(&session) {
            *newest = (conn + 1).max(*newest);
        }
    }

    /// A create in a session, near an object of this shard unless that is null. A create expects no version, but one
    /// that names another is another request.
    pub fn create_in(&mut self, seq: Seq, near: ObjectId, type_id: u32, expected_version: u64, args: &[u8]) -> Pending {
        let request = request_hash(true, type_id, near, expected_version, args);
        let fits = |s: &Shard, slot: u16| {
            if near.is_null() { s.fits(slot) } else { slot == near.slot() }
        };
        // Also a create that is refused or a repeat leaves a gap.
        let id = self.mint(|s, slot| !near.is_null() || fits(s, slot));
        if let Some(p) = self.replay(seq, request, ObjectId::NULL) {
            return Pending { create: true, ..p };
        }
        let Some(id) = id.filter(|id| fits(self, id.slot())).or_else(|| self.mint(fits)) else {
            return self.no_slots();
        };
        self.make(id, type_id, args, Some((seq, request)))
    }

    pub fn create(&mut self, type_id: u32, args: &[u8]) -> Pending {
        let Some(id) = self.new_id(true) else { return self.no_slots() };
        self.create_as(id, type_id, args)
    }

    /// `id`: fresh from a shard's `mint`, and owned by this one. A refused create uses it up but answers the null
    /// ID: an ID no client saw need not be remembered (AFR-R-34, M1).
    pub fn create_as(&mut self, id: ObjectId, type_id: u32, args: &[u8]) -> Pending {
        self.make(id, type_id, args, None)
    }

    fn make(&mut self, id: ObjectId, type_id: u32, args: &[u8], seq: Option<(Seq, u64)>) -> Pending {
        if !self.serves(id) {
            return self.moved(id, true);
        }
        if type_id < FIRST_USER_TYPE && CATALOG.iter().any(|t| t.0 == type_id) {
            let why = if args.is_empty() { Status::UnknownOp } else { Status::BadArgs };
            return self.reply(why, ObjectId::NULL, 0, 0);
        }
        let Some(t) = type_desc(type_id) else {
            return self.reply(Status::TypeMismatch, ObjectId::NULL, 0, 0);
        };
        let op = t.op(t.create_op).expect("type registers its create op");
        let Apply::Create(apply) = op.apply else { unreachable!("create_op is a create") };
        if args.len() > op.max_args {
            return self.reply(Status::BadArgs, ObjectId::NULL, 0, 0);
        }
        let session = seq.map_or(0, |_| wal::record_size(session::SIZE));
        if !self.admit(wal::record_size(t.max_size) + session, WAITER + op.max_result as u64) {
            return self.reply(Status::Overloaded, ObjectId::NULL, 0, 0);
        }
        let mut payload = vec![0u8; t.initial_size];
        if let Err(rej) = (op.validate)(&payload, args) {
            return Self::rejected(rej, self.reply(Status::BadArgs, ObjectId::NULL, 0, 0));
        }
        apply(&mut payload, args);
        if let Some((seq, request)) = seq {
            self.remember(seq, request, id, 1, wal::record_size(payload.len()));
        }
        self.insert(id, type_id, t.schema_ver, payload)
    }

    fn insert(&mut self, id: ObjectId, type_id: u32, schema_ver: u16, payload: Vec<u8>) -> Pending {
        self.stats.payload_bytes += payload.len() as u64;
        let mut o = Object { type_id, schema_ver, version: 1, payload, last_lsn: 0, deleted: false };
        let lsn = o.log(&mut self.wal, RecType::Create, id, 0);
        self.index.insert(o.key(), id);
        assert!(self.objects.insert(id, o).is_none(), "ObjectID minted twice: {id}");
        Pending { create: true, ..self.reply(Status::Ok, id, 1, lsn) }
    }

    pub fn execute(&mut self, id: ObjectId, op_id: u32, args: &[u8], opts: ExecOptions) -> Pending {
        let desc = op_desc(op_id);
        if let Some((_, OpDesc { apply: Apply::Read(_), .. })) = desc {
            if !self.serves(id) {
                return self.moved(id, false);
            }
            let p = self.run(id, desc, args, opts, opts.allow_undurable, None);
            // It changed nothing, so it can still be refused.
            let waits = !self.durable(p.wait_lsn);
            if waits && !self.admit(0, WAITER + p.reply.result.len() as u64) {
                return self.reply(Status::Overloaded, id, 0, 0);
            }
            return p;
        }
        let mutation = desc.filter(|(_, op)| !matches!(op.apply, Apply::Create(_) | Apply::Delete));
        let seq = opts.session.filter(|_| mutation.is_some());
        let seq = seq.map(|s| (s, request_hash(false, op_id, id, opts.expected_version, args)));
        if let Some((s, request)) = seq
            && let Some(p) = self.replay(s, request, id)
        {
            return p;
        }
        if !self.serves(id) {
            return self.moved(id, false); // only now: what it ran before the slot went still has its answer here
        }
        let lazy = opts.allow_undurable || (mutation.is_some() && opts.durability == Durability::Applied);
        let (wal, waiter) = match mutation {
            Some((_, OpDesc { apply: Apply::Reply(_) | Apply::Unlogged(_), .. })) => (0, if lazy { 0 } else { WAITER }),
            // Its own record and that of a second object of this shard, which a transfer writes too.
            Some((t, op)) => {
                let waits = opts.durability == Durability::Durable;
                let waiter = if waits { WAITER + op.max_result as u64 } else { 0 };
                let session = seq.map_or(0, |_| wal::record_size(session::SIZE));
                (wal::record_size(t.max_size) + largest_record() + session, waiter)
            }
            None => (0, if lazy { 0 } else { WAITER }),
        };
        if !self.admit(wal, waiter) {
            return self.reply(Status::Overloaded, id, 0, 0);
        }
        self.run(id, desc, args, opts, lazy, seq)
    }

    fn run(
        &mut self,
        id: ObjectId,
        desc: Option<(&'static TypeDesc, &'static OpDesc)>,
        args: &[u8],
        opts: ExecOptions,
        lazy: bool,
        seq: Option<(Seq, u64)>,
    ) -> Pending {
        let Some(obj) = self.objects.get_mut(&id).filter(|o| !o.deleted) else {
            return self.not_found(id, lazy);
        };
        let (mut lsn, mut version) = (obj.last_lsn, obj.version);
        let (t, op) = match desc {
            None | Some((_, OpDesc { apply: Apply::Create(_) | Apply::Delete, .. })) => {
                return self.observed(Status::UnknownOp, id, 0, lsn, lazy);
            }
            Some(known) => known,
        };
        if t.type_id != obj.type_id {
            return self.observed(Status::TypeMismatch, id, 0, lsn, lazy);
        }
        if args.len() > op.max_args || matches!(op.apply, Apply::Reply(_) | Apply::Unlogged(_)) {
            return self.observed(Status::BadArgs, id, 0, lsn, lazy); // no client may call a follow-up
        }
        if opts.expected_version != 0 && opts.expected_version != version {
            return self.observed(Status::VersionConflict, id, version, lsn, lazy);
        }
        let second = if let Apply::Pair(p) = &op.apply { (p.second)(args) } else { None };
        if second == Some(id) {
            return self.observed(Status::BadArgs, id, version, lsn, lazy);
        }
        if let Err(rej) = (op.validate)(&obj.payload, args) {
            return Self::rejected(rej, self.observed(Status::BadArgs, id, version, lsn, lazy));
        }
        let mut result = Vec::new();
        let wait = match &op.apply {
            Apply::Read(read) => {
                read(&obj.payload, args, &mut result);
                if opts.allow_undurable { 0 } else { lsn }
            }
            Apply::Mutate(apply) => {
                let mut old = [0; MAX_KEY];
                let n = t.key(&obj.payload).len();
                old[..n].copy_from_slice(t.key(&obj.payload));
                apply(&mut obj.payload, args, &mut result);
                debug_assert!((t.check)(&obj.payload));
                version += 1;
                obj.version = version;
                let obj = if let Some((seq, request)) = seq {
                    let size = wal::record_size(obj.payload.len());
                    self.remember(seq, request, id, version, size);
                    self.objects.get_mut(&id).unwrap()
                } else {
                    obj
                };
                lsn = obj.log(&mut self.wal, RecType::Update, id, 0);
                let key = t.key(&obj.payload);
                if key != &old[..n] {
                    self.index.remove(&old[..n], id, if self.wal.is_some() { lsn } else { 0 });
                    self.index.insert(key, id);
                }
                if opts.durability == Durability::Durable { lsn } else { 0 }
            }
            Apply::Pair(p) => {
                let second = second.expect("validated");
                (version, lsn) = match self.run_pair(id, p, second, args, seq, &mut result) {
                    Ok(made) => made,
                    Err((Some(rej), seen)) => {
                        return Self::rejected(rej, self.observed(Status::BadArgs, id, version, seen, lazy));
                    }
                    Err((None, seen)) => {
                        self.stats.refused_exchange += 1;
                        return self.observed(Status::Overloaded, id, version, seen, lazy);
                    }
                };
                if opts.durability == Durability::Durable { lsn } else { 0 }
            }
            Apply::Create(_) | Apply::Delete | Apply::Reply(_) | Apply::Unlogged(_) => unreachable!("refused above"),
        };
        if result.len() > op.max_result {
            eprintln!("snc: handler contract violated: result larger than max_result (op {})", op.name);
            std::process::abort();
        }
        let mut p = self.reply(Status::Ok, id, version, wait);
        p.reply.durable = self.durable(lsn);
        p.reply.result = result;
        p
    }

    /// Changes `id`, and `second` with it if this shard owns that; else that is a follow-up's to change. The new version
    /// and its LSN, or why not (None: too many exchanges) and the LSN that was decided on.
    fn run_pair(
        &mut self,
        id: ObjectId,
        p: &Pair,
        second: ObjectId,
        args: &[u8],
        seq: Option<(Seq, u64)>,
        result: &mut Vec<u8>,
    ) -> Result<(u64, u64), (Option<Reject>, u64)> {
        let (here, full) = (self.fits(second.slot()), self.exchanges_full());
        let [obj, other] = self.objects.pair(&id, &second);
        let obj = obj.expect("looked up by run");
        let other = other.filter(|_| here);
        let seen = other.as_ref().map_or(0, |o| o.last_lsn).max(obj.last_lsn);
        let mut other = other.filter(|o| !o.deleted && o.type_id == obj.type_id);
        (p.validate)(&obj.payload, other.as_ref().map(|o| &o.payload[..]), args).map_err(|rej| (Some(rej), seen))?;
        if other.is_none() && full {
            return Err((None, seen));
        }
        let version = obj.version + 1;
        let before = obj.payload.len();
        let sends = (p.apply)(version, &mut obj.payload, other.as_mut().map(|o| &mut o.payload[..]), args, result);
        self.stats.payload_bytes += (obj.payload.len() - before) as u64;
        obj.version = version;
        let size = wal::record_size(obj.payload.len());
        if let Some(o) = other {
            o.version += 1;
            let session = seq.map_or(0, |_| wal::record_size(session::SIZE));
            o.log(&mut self.wal, RecType::Update, second, session + size);
        }
        if let Some((seq, request)) = seq {
            self.remember(seq, request, id, version, size);
        }
        let lsn = self.objects.get_mut(&id).unwrap().log(&mut self.wal, RecType::Update, id, 0);
        if let Some(what) = sends {
            self.reopen(id);
            let i = self.follow_ups.begin(id, second, what);
            self.follow_ups.send(i, lsn, self.safe());
        }
        Ok((version, lsn))
    }

    fn exchanges_full(&self) -> bool {
        self.intake.on && self.follow_ups.live() >= self.intake.budget
    }

    /// Too many follow-ups wait here for a new change to go before them.
    pub fn crowded(&self) -> bool {
        self.follow_ups.counts().now > BACKLOG
    }

    /// Whether what another shard sent is refused for that. `op_id`: None to create or delete.
    pub fn refuses_forwarded(&mut self, op_id: Option<u32>) -> bool {
        let refused = self.intake.on
            && self.crowded()
            && op_id.is_none_or(|op| op_desc(op).is_some_and(|(_, d)| !matches!(d.apply, Apply::Read(_))));
        self.stats.refused_owner += u64::from(refused);
        refused
    }

    /// What one follow-up may log: its target's record and one more.
    fn follow_up_need() -> u64 {
        2 * largest_record() as u64
    }

    /// Follow-ups log no more than this before a flush takes it.
    fn follow_up_cap(&self) -> u64 {
        let clients = self.admission.wal_buffer_bytes;
        (2 * clients).max(clients + Self::follow_up_need())
    }

    /// Whether one more follow-up may run: this node serves, and the log has room. They come after clients' requests in
    /// the queue for the log but may fill it further, so those never keep them out.
    fn takes_follow_ups(&self) -> bool {
        let active = self.wal.as_ref().map_or(0, |w| w.active_bytes() as u64);
        self.authorized() && (!self.intake.on || active + Self::follow_up_need() <= self.follow_up_cap())
    }

    /// Runs one.
    fn follow_up(&mut self, i: Item) {
        let answer = self.follow_up_answer(i);
        self.reopen(i.target);
        let Some((what, lsn)) = answer else { return self.follow_ups.end(&i) };
        let back = self.follow_ups.answer(&i, what);
        self.follow_ups.send(back, lsn, self.safe());
    }

    /// What goes back to its source, and the record that reflects.
    fn follow_up_answer(&mut self, i: Item) -> Option<(FollowUp, u64)> {
        let desc = op_desc(i.what.op).filter(|(_, op)| !matches!(op.apply, Apply::Create(_) | Apply::Delete));
        let found = self.objects.get_mut(&i.target);
        let seen = found.as_ref().map_or(0, |o| o.last_lsn).max(self.recovered);
        let found = found.filter(|o| !o.deleted).zip(desc).filter(|(o, (t, _))| o.type_id == t.type_id);
        let Some((obj, (t, op))) = found else {
            // It waits until the delete is durable: undone by a crash, that would bring the target back (X-21).
            let what = FollowUp { op: i.what.fail_op, fail_op: 0, ..i.what };
            return (what.op != 0).then_some((what, seen));
        };
        // Only another node sends one that is none. It is not run, and this node goes on.
        let none = !matches!(op.apply, Apply::Reply(_) | Apply::Unlogged(_));
        if none && !replace(&mut self.odd, true) {
            eprintln!("snc: shard {}: dropped a follow-up to op {}, which is not a follow-up op", self.id, op.op_id);
        }
        if none || i.source.is_null() || usize::from(i.what.len) != op.max_args {
            return None;
        }
        let before = obj.payload.len() as u64;
        let sends = match op.apply {
            Apply::Reply(apply) => {
                let what = apply(i.source, &mut obj.payload, i.what.args);
                obj.version += 1;
                let lsn = obj.log(&mut self.wal, RecType::Update, i.target, 0);
                what.map(|what| (what, lsn))
            }
            Apply::Unlogged(apply) => {
                apply(i.source, &mut obj.payload, i.what.args);
                None
            }
            _ => unreachable!("refused above"),
        };
        debug_assert!((t.check)(&obj.payload));
        self.stats.payload_bytes = self.stats.payload_bytes - before + obj.payload.len() as u64;
        sends
    }

    /// Runs the follow-ups for this shard's own objects while the log has room, and has some of those that are to send
    /// again what they have unfinished do so. Whether there was anything to do.
    pub fn run_follow_ups(&mut self) -> bool {
        if self.fenced() {
            return false; // the new primary asks for them again
        }
        let mut did = false;
        if self.resume && self.resuming.is_empty() {
            self.start_pass();
        }
        for _ in 0..PAGE {
            if self.adopting || self.exchanges_full() {
                break;
            }
            let Some(source) = self.resuming.pop() else { break };
            did = true;
            let Some(o) = self.objects.get(&source).filter(|o| !o.deleted && self.serves(source)) else { continue };
            self.stats.resumed += 1;
            // What it shows now may be newer than its last record, so it waits for the log as it stands.
            let lsn = self.wal.as_ref().map_or(0, |w| w.next_lsn() - 1);
            for (target, what) in o.unfinished() {
                let i = self.follow_ups.begin(source, target, what);
                self.follow_ups.send(i, lsn, self.safe());
            }
        }
        for _ in 0..self.follow_ups.counts().staged {
            if !self.takes_follow_ups() {
                self.stats.gated += 1;
                break;
            }
            did = true;
            if let Some(i) = self.follow_ups.next() {
                self.follow_up(i);
            }
        }
        did
    }

    /// What goes to that shard now.
    pub fn parcel(&mut self, shard: u16) -> Parcel {
        self.follow_ups.parcel(shard)
    }

    /// What came from that shard. Its follow-ups run with `run_follow_ups`.
    pub fn arrive(&mut self, from: u16, p: Parcel) {
        self.follow_ups.arrive(from, p);
    }

    pub fn delete(&mut self, id: ObjectId, opts: ExecOptions) -> Pending {
        if !self.serves(id) {
            return self.moved(id, false);
        }
        let lazy = opts.allow_undurable || opts.durability == Durability::Applied;
        // The tombstone waits, and the answer unless it is to come at once.
        let waiters = if opts.durability == Durability::Durable { 2 } else { 1 };
        if !self.admit(wal::record_size(0), waiters * WAITER) {
            return self.reply(Status::Overloaded, id, 0, 0);
        }
        let Some(obj) = self.objects.get(&id).filter(|o| !o.deleted) else {
            return self.not_found(id, lazy);
        };
        if obj.type_id < FIRST_USER_TYPE {
            return self.observed(Status::UnknownOp, id, 0, obj.last_lsn, lazy); // the runtime's own (AFR-R-40)
        }
        if opts.expected_version != 0 && opts.expected_version != obj.version {
            return self.observed(Status::VersionConflict, id, obj.version, obj.last_lsn, lazy);
        }
        let t = type_desc(obj.type_id).expect("objects have registered types");
        if let Some(op) = t.delete_op.and_then(|d| t.op(d))
            && let Err(rej) = (op.validate)(&obj.payload, &[])
        {
            return Self::rejected(rej, self.observed(Status::BadArgs, id, obj.version, obj.last_lsn, lazy));
        }
        let (version, lsn) = self.bury(id);
        let wait = if opts.durability == Durability::Durable { lsn } else { 0 };
        let mut p = self.reply(Status::Ok, id, version, wait);
        p.reply.durable = self.durable(lsn);
        p
    }

    /// Deletes a live object; its new version, and the record's LSN.
    fn bury(&mut self, id: ObjectId) -> (u64, u64) {
        let obj = self.objects.get_mut(&id).unwrap();
        obj.version += 1;
        obj.deleted = true;
        let payload = std::mem::take(&mut obj.payload);
        self.open.remove(&id);
        self.stats.payload_bytes -= payload.len() as u64;
        let version = obj.version;
        let lsn = obj.log(&mut self.wal, RecType::Delete, id, 0);
        let key = type_desc(obj.type_id).unwrap().key(&payload);
        self.index.remove(key, id, if self.wal.is_some() { lsn } else { 0 });
        if self.durable(lsn) {
            self.objects.remove(&id); // in memory
        } else {
            self.tombstones.push_back((id, lsn));
            self.hold(WAITER);
        }
        (version, lsn)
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
        let id = s.new_id(true).unwrap();
        for _ in 0..2 {
            let _ = s.create_as(id, crate::account::TYPE_ID, &args);
        }
    }
    /// The index follows the primary's records as they come: no start makes it again before a promotion.
    #[test]
    fn a_standbys_index_changes_with_its_records() {
        let d = TestDir::new("sb-index");
        let cfg = Config { standby: true, ..Config::default() };
        let (_, mut all) = Shard::start(d.path(), &leases(), &cfg, 1, |_| {}, |_| Box::new(|| {})).unwrap();
        node::write_history(d.path(), &([7; 16], Vec::new())).unwrap();
        let (a, b) = (ObjectId::new(9, 1), ObjectId::new(9, 2));
        let steps = [
            (RecType::Create, a, "x", [vec![a], vec![]]),
            (RecType::Create, b, "x", [vec![a, b], vec![]]),
            (RecType::Update, a, "y", [vec![b], vec![a]]),
            (RecType::Update, a, "y", [vec![b], vec![a]]),
            (RecType::Delete, b, "", [vec![], vec![a]]),
            (RecType::Delete, a, "", [vec![], vec![]]),
        ];
        let find = |s: &Shard, k: &[u8]| s.index.find(k).0.to_vec();
        for (lsn, (rec_type, id, email, want)) in (1..).zip(steps) {
            let mut payload = vec![0; if rec_type == RecType::Delete { 0 } else { crate::account::PAYLOAD_LEN }];
            if let Some(p) = payload.get_mut(32..41) {
                (p[0], p[8]) = (1, email.as_bytes()[0]);
            }
            let r = Record {
                lsn,
                rec_type,
                type_id: crate::account::TYPE_ID,
                id,
                version: lsn,
                schema_ver: 1,
                group_next: false,
                payload: &payload,
            };
            let mut raw = vec![0; wal::record_size(payload.len())];
            wal::encode(&r, &mut raw);
            all[0].install(&raw).unwrap();
            assert_eq!([find(&all[0], b"x"), find(&all[0], b"y")], want, "after LSN {lsn}");
        }
    }

    /// Nor does a standby go on to answer for a slot that its primary sealed.
    #[test]
    fn a_standby_goes_by_its_primarys_slot_records_as_they_come() {
        let d = TestDir::new("sb-slot");
        let g = |p| crate::cluster::parse(&format!("127.0.0.1:{p}:1")).unwrap().remove(0);
        let map = Map::new(vec![g(1), g(2)]).unwrap();
        let cfg = Config { standby: true, cluster: Some(Home::new(Arc::new(map), 0, 1)), ..Config::default() };
        let mut s = Shard::start(d.path(), &leases(), &cfg, 1, |_| {}, |_| Box::new(|| {})).unwrap().1.remove(0);
        node::write_history(d.path(), &([7; 16], Vec::new())).unwrap();
        for (lsn, phase) in [(1, slot::SEALED), (2, slot::NONE), (3, slot::ACTIVE)] {
            let state = slot::SlotState { slot: 7, phase, by: lsn, ..Default::default() };
            let payload = &state.encode()[..];
            let rec_type = if lsn == 1 { RecType::Create } else { RecType::Update };
            let (type_id, id) = (slot::TYPE_ID, ObjectId::new(9, 1));
            let r = Record { lsn, rec_type, type_id, id, version: lsn, schema_ver: 1, group_next: false, payload };
            let mut raw = vec![0; wal::record_size(payload.len())];
            wal::encode(&r, &mut raw);
            s.install(&raw).unwrap();
            assert_eq!(s.home.as_ref().unwrap().phase(7), phase);
        }
    }

    /// A standby's directory that starts as a primary: what it knows of a move is what the control plane says.
    #[test]
    fn a_leaving_slot_is_sealed_for_good_before_anything_is_served() {
        let (space, here) = ("11".repeat(16), " arrived=7:9:2");
        for (arrived, state, proof, by) in
            [("", "prepared", "sealed", 5), ("", "committed", "ok", 0), (here, "prepared", "missing", 0)]
        {
            let d = TestDir::new("leaving");
            let map = Map::new(crate::cluster::parse("127.0.0.1:1:1,127.0.0.1:2:1").unwrap()).unwrap();
            let mut cfg = Config { cluster: Some(Home::new(Arc::new(map), 0, 0)), ..Config::default() };
            let start = |cfg: &Config| {
                Shard::start(d.path(), &leases(), cfg, 1, |_| {}, |_| Box::new(|| {})).unwrap().1.remove(0)
            };
            drop(start(&cfg));
            node::write_role(d.path(), true).unwrap();
            node::write_authority(d.path(), crate::testdir::ID).unwrap();
            let said = format!(
                "{} cluster={space} epoch=2 nodes=1@127.0.0.1:1,2@127.0.0.1:1 groups=1/{space}/1:1:1,1/{space}/2:1:1 \
                 slots=0*4096{arrived} move=0000000000000005:7:0:1:3:{state}",
                if arrived.is_empty() { "v1" } else { "v2" }
            );
            let said = Placement::decode(&said).expect(&said);
            cfg.placement = Some(Arc::new(move || Some(said.clone())));
            let r = start(&cfg).report(7);
            assert_eq!((r.proof, r.durable, r.map_epoch, r.state.by), (proof, true, 2, by), "{arrived} {state}");
        }
    }
}
