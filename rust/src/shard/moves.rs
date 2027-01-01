//! What a shard does for the move of a slot (docs/MIGRATION.md): the source seals it, so that nothing in it changes any
//! more, and hands out its objects; the destination stages them and serves them once the map says so and its own record
//! of the move proves that all of them are there.

use std::collections::BTreeMap;

use super::*;
use crate::cluster::Arrival;
use crate::placement::Move;
use crate::slot::{ACTIVE, NONE, SEALED, STAGED, SlotState, UNPROVEN};
use crate::trace;

/// So many IDs of a slot are listed at once.
const WALK: usize = 4096;

/// An object as it travels.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    pub id: ObjectId,
    pub version: u64,
    pub type_id: u32,
    pub schema_ver: u16,
    pub crc: u32,
    /// None: the other side has it.
    pub payload: Option<Vec<u8>>,
}

fn image_crc(type_id: u32, schema_ver: u16, payload: &[u8]) -> u32 {
    let (t, v) = (type_id.to_le_bytes(), schema_ver.to_le_bytes());
    crc32c_from(crc32c_from(0, &[t[0], t[1], t[2], t[3], v[0], v[1]]), payload)
}

/// What the digest of a slot is the sum of.
fn digest(id: ObjectId, version: u64, crc: u32) -> u64 {
    let mut x = id.hash() ^ version.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (u64::from(crc) << 17);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

impl Object {
    fn crc(&self) -> u32 {
        image_crc(self.type_id, self.schema_ver, &self.payload)
    }

    /// The runtime's own stay where they are.
    fn moves(&self) -> bool {
        !self.deleted && self.type_id >= FIRST_USER_TYPE
    }

    fn is(&self, i: &Image) -> bool {
        !self.deleted && self.version == i.version && self.crc() == i.crc
    }

    fn travels(&self, id: ObjectId) -> Image {
        let (version, type_id, schema_ver) = (self.version, self.type_id, self.schema_ver);
        Image { id, version, type_id, schema_ver, crc: self.crc(), payload: None }
    }
}

/// A slot as its shard sees it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    pub state: SlotState,
    pub durable: bool,
    pub serving: bool,
    pub map_group: u16,
    pub map_epoch: u64,
    /// Objects here now, and their digest.
    pub live: (u64, u64),
    pub proof: &'static str,
    pub arrived: Arrival,
}

/// How much of a stage one turn of the shard does; one object is always done.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub time: Duration,
    pub bytes: u64,
    /// The next turn waits while more than this is logged and not durable.
    pub window: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Step {
    #[default]
    Admit,
    Check,
    Put,
    Scan,
    Drop,
    Stage,
    /// Only for the report.
    Count,
    Done,
}

/// A request to stage objects, on its way through those steps.
#[derive(Default, Debug)]
pub struct Chain {
    pub slot: u16,
    pub by: u64,
    pub from: u16,
    pub epoch: u64,
    /// The slot is sealed: these are all its objects, this many, with this digest.
    pub last: bool,
    pub count: u64,
    pub digest: u64,
    pub images: Vec<Image>,

    pub step: Step,
    at: usize,
    token: u64,
    /// The step that walks the slot's objects here: the next of them, how many it has taken, and `Table::changes`.
    here: Vec<ObjectId>,
    seen: usize,
    changes: u32,
    listed: IdMap<()>,
    gone: Vec<ObjectId>,
    pub live: (u64, u64),
    /// The record that must be durable before an OK.
    pub lsn: u64,
    /// Logged and perhaps not durable: up to where, and how much.
    unsynced: VecDeque<(u64, u64)>,
    waits: u64,
    pub put: u64,
    pub dropped: u64,
    pub bytes: u64,
}

impl Chain {
    pub fn new((slot, by, from, epoch): (u16, u64, u16, u64), last: Option<(u64, u64)>, images: Vec<Image>) -> Chain {
        let (count, digest) = last.unwrap_or_default();
        // Here, not on the shard's time.
        let listed = images.iter().filter(|_| last.is_some()).map(|i| (i.id, ())).collect();
        Chain { slot, by, from, epoch, last: last.is_some(), count, digest, images, listed, ..Chain::default() }
    }

    pub fn unsynced(&self) -> u64 {
        self.waits
    }

    /// What must be durable for no more than `window` to be left.
    pub fn until(&self, window: u64) -> u64 {
        let mut left = self.waits;
        let enough = |&&(_, n): &&(u64, u64)| {
            left -= n;
            left <= window
        };
        self.unsynced.iter().find(enough).map_or(0, |e| e.0)
    }

    fn logged(&mut self, lsn: u64, bytes: usize) {
        self.lsn = lsn;
        self.unsynced.push_back((lsn, bytes as u64));
        self.waits += bytes as u64;
        self.bytes += bytes as u64;
    }

    fn goes_to(&mut self, step: Step) {
        (self.step, self.at) = (step, 0);
    }

    fn walks(&mut self, changes: u32) {
        (self.seen, self.changes, self.live) = (0, changes, (0, 0));
        self.here.clear();
        self.gone.clear();
    }
}

impl Shard {
    pub(super) fn find_states(&mut self) {
        let of = |(id, o): (&ObjectId, &Object)| (SlotState::decode(&o.payload).slot, *id);
        self.states = self.objects.iter().filter(|(_, o)| o.type_id == slot::TYPE_ID).map(of).collect();
        self.judge_all();
    }

    fn state(&self, slot: u16) -> Option<(SlotState, u64)> {
        let o = self.objects.get(self.states.get(&slot)?)?;
        Some((SlotState::decode(&o.payload), o.last_lsn))
    }

    /// The record that says whether this shard serves the slot.
    pub(super) fn state_lsn(&self, slot: u16) -> u64 {
        self.state(slot).map_or(0, |s| s.1)
    }

    /// Where a sealed slot goes.
    pub(super) fn leaves_to(&self, slot: u16) -> Option<u16> {
        self.state(slot).filter(|(s, _)| s.phase == SEALED).map(|(s, _)| s.group)
    }

    /// Logs it as a change of any object is.
    fn write_state(&mut self, s: SlotState) -> u64 {
        let known = self.states.get(&s.slot).copied();
        let id = known.unwrap_or_else(|| {
            let here = |shard: &Shard, slot: u16| slot % shard.shards == shard.id;
            let own = self.mint(|shard, slot| here(shard, slot) && shard.owns_slot(slot));
            own.or_else(|| self.mint(here)).expect("every shard has slots")
        });
        if known.is_none() {
            let (type_id, schema_ver, payload) = (slot::TYPE_ID, slot::TYPE.schema_ver, vec![0; slot::SIZE]);
            self.stats.payload_bytes += slot::SIZE as u64;
            self.objects.insert(id, Object { type_id, schema_ver, version: 0, payload, last_lsn: 0, deleted: false });
            self.states.insert(s.slot, id);
        }
        let o = self.objects.get_mut(&id).unwrap();
        o.payload.copy_from_slice(&s.encode());
        o.version += 1;
        let lsn = o.log(&mut self.wal, if known.is_some() { RecType::Update } else { RecType::Create }, id, 0);
        self.judge(s.slot);
        lsn
    }

    /// Every slot of this shard, also one without a record: that is what a lost one looks like.
    fn judge_all(&mut self) {
        (self.id..SLOTS as u16).step_by(self.shards.into()).for_each(|s| self.judge(s));
    }

    /// Decides whether this node may serve the slot; all its shards go by that.
    pub(super) fn judge(&mut self, slot: u16) {
        let Some(h) = &self.home else { return };
        let (s, a) = (self.state(slot).map(|s| s.0), h.map.arrived[usize::from(slot)]);
        let st = s.unwrap_or_default();
        let proven = st.phase > ACTIVE || !h.owns(slot) || st.proves(a);
        h.set_phase(slot, if proven { st.phase } else { UNPROVEN });
        if !proven || (st.phase == STAGED && h.owns(slot) && st.by < a.by) {
            if self.lacking.insert(slot, a.by) != Some(a.by) {
                let what = ["none", "active", "sealed", "staged"][usize::from(st.phase)];
                let how = if st.phase == STAGED {
                    " (older)"
                } else if st.unsealed() {
                    " unsealed"
                } else {
                    ""
                };
                eprintln!(
                    "snc: shard {}: slot {slot} MIGRATION_STATE_INCOMPLETE: placement says arrived by move {:x} at \
                     epoch {}; local state {what} move {:x}{how} - not serving",
                    self.id, a.by, a.epoch, st.by
                );
                trace::emit(format_args!(
                    "slot_unproven slot={slot} move={:x} local_phase={} local_move={:x}",
                    a.by, st.phase, st.by
                ));
            }
        } else {
            self.lacking.remove(&slot);
        }
    }

    /// Slots that the map gives this group and nothing here proves.
    pub fn unproven(&self) -> usize {
        self.lacking.len()
    }

    /// Why this node serves the slot, or not.
    fn proof(&self, h: &Home, slot: u16, s: Option<SlotState>) -> &'static str {
        match h.phase(slot) {
            _ if !h.owns(slot) => "foreign",
            SEALED => "sealed",
            STAGED if !self.lacking.contains_key(&slot) => "staged",
            NONE | ACTIVE => "ok",
            // What is here is newer than this node's map.
            UNPROVEN if s.is_some_and(|s| !s.unsealed() && s.by > h.map.arrived[usize::from(slot)].by) => "stale-map",
            _ => "missing",
        }
    }

    /// Without the count of its objects.
    pub fn report_state(&self, slot: u16) -> Report {
        let s = self.state(slot);
        let Some(h) = &self.home else {
            return Report { proof: "ok", durable: true, serving: true, ..Report::default() };
        };
        Report {
            state: s.map_or(SlotState { slot, ..SlotState::default() }, |s| s.0),
            durable: s.is_none_or(|s| self.durable(s.1)),
            serving: h.serves(slot) && !self.is_standby(),
            map_group: h.map.group_of[usize::from(slot)].into(),
            map_epoch: h.map.epoch,
            live: (0, 0),
            proof: self.proof(h, slot, s.map(|s| s.0)),
            arrived: h.map.arrived[usize::from(slot)],
        }
    }

    pub fn report(&self, slot: u16) -> Report {
        Report { live: self.sum(slot), ..self.report_state(slot) }
    }

    fn sum(&self, slot: u16) -> (u64, u64) {
        let all = self.objects.slot(slot).iter().filter(|(_, o)| o.moves());
        all.fold((0, 0), |(n, sum), (id, o)| (n + 1, sum.wrapping_add(digest(*id, o.version, o.crc()))))
    }

    /// Every slot with a record here.
    pub fn slot_states(&self) -> Vec<Report> {
        self.states.keys().map(|&slot| self.report_state(slot)).collect()
    }

    /// What is here of a slot, without the payloads.
    pub fn images(&self, slot: u16) -> Vec<Image> {
        self.objects.slot(slot).iter().filter(|(_, o)| o.moves()).map(|(id, o)| o.travels(*id)).collect()
    }

    /// Whether the record is durable, for whoever waits for that; or why it never will be.
    pub fn settled_at(&self, lsn: u64) -> Result<bool, Status> {
        if self.fenced() { Err(Status::Fenced) } else { Ok(self.durable(lsn)) }
    }

    /// What has to be durable before the state under that seal may be shown.
    pub fn sealed_at(&self, slot: u16, by: u64) -> u64 {
        self.state(slot).filter(|(s, _)| s.phase == SEALED && s.by == by).map_or(0, |s| s.1)
    }

    fn may_move(&self) -> Result<(), Status> {
        if self.home.is_none() || self.is_standby() { Err(Status::Standby) } else { Ok(()) }
    }

    /// Nothing in the slot changes from here on. All that changed before is in the log before the seal. Its LSN.
    pub fn seal(&mut self, slot: u16, by: u64, to: u16, epoch: u64) -> Result<u64, Status> {
        self.may_move()?;
        self.seal_here(slot, by, to, epoch)
    }

    fn seal_here(&mut self, slot: u16, by: u64, to: u16, epoch: u64) -> Result<u64, Status> {
        let (was, lsn) = self.state(slot).unwrap_or_default();
        // Moves are numbered upwards. A request for an older one is late, and one whose seal was undone never returns.
        if was.by > by || (was.by == by && was.unsealed()) {
            return Err(Status::Migrating);
        }
        match was.phase {
            SEALED if was.by == by => Ok(lsn),
            SEALED | STAGED => Err(Status::Migrating),
            _ if !self.owns_slot(slot) => Err(Status::Moved),
            // A seal that is undone proves the slot, so there is none without proof.
            _ if !self.home.as_ref().is_some_and(|h| h.serves(slot)) => Err(Status::Migrating),
            prior => {
                let (count, digest) = self.sum(slot);
                let lsn = self.write_state(SlotState {
                    slot,
                    phase: SEALED,
                    prior,
                    group: to,
                    flags: 0,
                    by,
                    epoch,
                    count,
                    digest,
                });
                eprintln!("snc: shard {}: slot {slot} sealed for move {by:x} ({count} objects)", self.id);
                Ok(lsn)
            }
        }
    }

    /// The start barrier (docs/MIGRATION_FAIL_CLOSED.md 5a): the seal of a slot that is on its way may not have reached
    /// this log. So it is sealed before anything is served, also when the move is only about to do that.
    pub(crate) fn reseal(&mut self, m: &Move) {
        let (slot, by) = (m.slot, m.id);
        if slot % self.shards != self.id || self.state(slot).is_some_and(|(s, _)| s.phase == SEALED && s.by == by) {
            return;
        }
        if self.home.as_ref().is_some_and(|h| h.phase(slot) == UNPROVEN) {
            let why = "unproven here, so not served";
            return eprintln!("snc: shard {}: slot {slot} not re-sealed for move {by:x}: {why}", self.id);
        }
        let done = match self.seal_here(slot, by, m.to, m.epoch) {
            Ok(_) => "OK",
            Err(Status::Moved) => "E_MOVED",
            Err(_) => "E_MIGRATING",
        };
        eprintln!("snc: shard {}: slot {slot} re-sealed for move {by:x} at the start barrier: {done}", self.id);
        trace::emit(format_args!("slot_resealed slot={slot} move={by:x} status={done}"));
    }

    /// Its move was given up.
    pub fn unseal(&mut self, slot: u16, by: u64) -> Result<u64, Status> {
        self.may_move()?;
        let (mut s, lsn) = self.state(slot).unwrap_or_default();
        if s.phase <= ACTIVE {
            return Ok(lsn);
        }
        if s.phase != SEALED || s.by != by {
            return Err(Status::Migrating);
        }
        s.unseal();
        let lsn = self.write_state(s);
        eprintln!("snc: shard {}: slot {slot} unsealed (move {by:x} aborted)", self.id);
        self.follow_ups.release();
        self.resume_slot(slot);
        Ok(lsn)
    }

    /// The slot's objects, with the payloads that are not in `have`, and their count and digest. `last`: as sealed; else
    /// what is durable of them so far.
    pub fn export(&self, slot: u16, by: u64, last: bool, have: &[Image]) -> Result<(Vec<Image>, (u64, u64)), Status> {
        self.may_move()?;
        let (s, lsn) = self.state(slot).unwrap_or_default();
        let sealed = s.phase == SEALED && s.by == by;
        if last && !(sealed && self.durable(lsn)) {
            return Err(Status::Migrating);
        }
        if !sealed {
            let h = self.home.as_ref().expect("checked by may_move");
            if s.phase <= ACTIVE && !h.owns(slot) {
                return Err(Status::Moved);
            }
            if !h.serves(slot) {
                return Err(Status::Migrating);
            }
        }
        let have: IdMap<_> = have.iter().map(|i| (i.id, (i.version, i.crc))).collect();
        let (mut out, mut sum) = (Vec::new(), 0u64);
        for (id, o) in self.objects.slot(slot).iter().filter(|(_, o)| o.moves()) {
            if id.lease() < FIRST_BLOCK_LEASE {
                return Err(Status::Lineage);
            }
            // A version that a crash may still undo must not be anywhere else.
            if !last && !self.durable(o.last_lsn) {
                continue;
            }
            let mut i = o.travels(*id);
            if have.get(id) != Some(&(i.version, i.crc)) {
                i.payload = Some(o.payload.clone());
            }
            sum = sum.wrapping_add(digest(*id, i.version, i.crc));
            out.push(i);
        }
        let n = out.len() as u64;
        Ok((out, (n, sum)))
    }

    /// Does some more of the chain: until it is done, or not OK. Only what is in the log is left of one that is given up;
    /// the slot is not served, and a later chain finds it.
    pub fn stage(&mut self, c: &mut Chain, most: &Limits) -> Status {
        let r = if c.step == Step::Admit { self.stage_admit(c) } else { self.stage_some(c, most) };
        if r.is_err() || c.step == Step::Done {
            self.stage_over(c);
        }
        r.err().unwrap_or(Status::Ok)
    }

    pub fn stage_over(&mut self, c: &mut Chain) {
        if self.staging.get(&c.slot).is_some_and(|s| s.0 == c.token) {
            self.staging.remove(&c.slot);
        }
    }

    fn stage_admit(&mut self, c: &mut Chain) -> Result<(), Status> {
        self.may_move()?;
        let (s, lsn) = self.state(c.slot).unwrap_or_default();
        if s.by > c.by {
            return Err(Status::Migrating);
        }
        let staged = s.phase == STAGED && s.by == c.by;
        if staged && !c.last {
            return Err(Status::Migrating); // a late one from before the seal
        }
        if staged && (s.count, s.digest) != (c.count, c.digest) {
            return Err(Status::VersionConflict);
        }
        if !staged && self.owns_slot(c.slot) {
            return Err(Status::Moved); // here it is the source, never the destination
        }
        // One at a time: whoever asks again for the same move is answered by what this one did. A newer one takes over.
        if self.staging.get(&c.slot).is_some_and(|s| s.1 >= c.by) {
            return Err(Status::Overloaded);
        }
        self.tokens += 1;
        c.token = self.tokens;
        self.staging.insert(c.slot, (c.token, c.by));
        if staged {
            (c.lsn, c.live) = (lsn, (s.count, s.digest));
        }
        c.goes_to(if staged { Step::Done } else { Step::Check });
        Ok(())
    }

    fn stage_some(&mut self, c: &mut Chain, most: &Limits) -> Result<(), Status> {
        if self.fenced() {
            return Err(Status::Fenced);
        }
        self.may_move()?;
        if self.staging.get(&c.slot).is_none_or(|s| s.0 != c.token) {
            return Err(Status::Migrating);
        }
        if self.owns_slot(c.slot) {
            return Err(Status::Moved);
        }
        while let Some(&(lsn, bytes)) = c.unsynced.front()
            && self.durable(lsn)
        {
            c.unsynced.pop_front();
            c.waits -= bytes;
        }
        let (from, before) = (Instant::now(), c.bytes);
        let first = c.step;
        loop {
            self.stage_one(c)?;
            let full = matches!(c.step, Step::Put | Step::Drop) && c.unsynced() > most.window;
            // The mark that it is all here goes into the log in a turn of its own.
            let alone = c.step == Step::Stage && first != Step::Stage && most.time != Duration::MAX;
            if c.step == Step::Done || full || alone || c.bytes - before >= most.bytes || from.elapsed() >= most.time {
                return Ok(());
            }
        }
    }

    /// One object of the step it is at, or the way to the next one.
    fn stage_one(&mut self, c: &mut Chain) -> Result<(), Status> {
        let at = c.at;
        c.at += 1;
        match c.step {
            // All of them, before anything is changed.
            Step::Check => match c.images.get(at) {
                Some(i) => {
                    self.may_stage(c.slot, i)?;
                }
                None => c.goes_to(Step::Put),
            },
            Step::Put => match c.images.get_mut(at) {
                Some(i) => {
                    let (id, here) = (i.id, self.objects.get(&i.id).is_some_and(|o| o.is(i)));
                    if let Some(p) = i.payload.take().filter(|_| !here) {
                        let size = wal::record_size(p.len());
                        let lsn = self.put(id, i.version, i.type_id, i.schema_ver, p);
                        c.put += 1;
                        c.logged(lsn, size);
                    }
                }
                None => {
                    c.walks(self.objects.changes(c.slot));
                    c.goes_to(if c.last { Step::Scan } else { Step::Count });
                }
            },
            // Of the last one: nothing else may be here. What is not listed is gone at the source.
            Step::Scan | Step::Count => match c.here.pop() {
                // An object of the runtime's own came or went, so the order is another.
                _ if c.changes != self.objects.changes(c.slot) => c.walks(self.objects.changes(c.slot)),
                Some(id) => match self.objects.get(&id).filter(|o| o.moves()) {
                    Some(_) if c.last && !c.listed.contains_key(&id) => c.gone.push(id),
                    Some(o) => c.live = (c.live.0 + 1, c.live.1.wrapping_add(digest(id, o.version, o.crc()))),
                    None => {}
                },
                None if c.seen < self.objects.slot(c.slot).len() => {
                    c.here.extend(self.objects.some(c.slot, c.seen, WALK));
                    c.seen += c.here.len();
                }
                None if !c.last => c.goes_to(Step::Done),
                None if c.live != (c.count, c.digest) => return Err(Status::VersionConflict),
                None => c.goes_to(Step::Drop),
            },
            Step::Drop => match c.gone.get(at) {
                Some(id) => {
                    let lsn = self.take_out(*id);
                    c.dropped += 1;
                    c.logged(lsn, wal::record_size(0));
                }
                None => c.goes_to(Step::Stage),
            },
            Step::Stage => {
                let (slot, by, n) = (c.slot, c.by, c.count);
                c.lsn = self.write_state(SlotState {
                    slot,
                    phase: STAGED,
                    prior: NONE,
                    group: c.from,
                    flags: 0,
                    by,
                    epoch: c.epoch,
                    count: n,
                    digest: c.digest,
                });
                eprintln!("snc: shard {}: slot {slot} staged for move {by:x} ({n} objects)", self.id);
                c.goes_to(Step::Done);
            }
            Step::Admit | Step::Done => unreachable!("not a step that goes on"),
        }
        Ok(())
    }

    fn may_stage(&self, slot: u16, i: &Image) -> Result<(), Status> {
        if i.id.slot() != slot || i.type_id < FIRST_USER_TYPE {
            return Err(Status::BadArgs);
        }
        let here = self.objects.get(&i.id);
        let Some(p) = &i.payload else {
            return here.filter(|o| o.is(i)).map(drop).ok_or(Status::VersionConflict);
        };
        let fits = |t: &TypeDesc| t.schema_ver == i.schema_ver && p.len() <= t.max_size && (t.check)(p);
        if !type_desc(i.type_id).is_some_and(fits) || image_crc(i.type_id, i.schema_ver, p) != i.crc {
            return Err(Status::BadArgs);
        }
        // The source only ever goes forward.
        if here.is_some_and(|o| !o.deleted && o.version > i.version) { Err(Status::VersionConflict) } else { Ok(()) }
    }

    fn put(&mut self, id: ObjectId, version: u64, type_id: u32, schema_ver: u16, payload: Vec<u8>) -> u64 {
        self.max_lease = self.max_lease.max(id.lease());
        self.stats.payload_bytes += payload.len() as u64;
        let was = self.objects.remove(&id);
        let mut o = Object { type_id, schema_ver, version, payload, last_lsn: 0, deleted: false };
        let lsn = o.log(&mut self.wal, if was.is_some() { RecType::Update } else { RecType::Create }, id, 0);
        let old = was.as_ref().map_or(&[][..], Object::key);
        if old != o.key() {
            self.index.remove(old, id, lsn);
            self.index.insert(o.key(), id);
        }
        self.stats.payload_bytes -= was.as_ref().map_or(0, |o| o.payload.len() as u64);
        self.objects.insert(id, o);
        self.reopen(id);
        lsn
    }

    /// Nobody was ever told of it here, so nothing stays to remember it by.
    fn take_out(&mut self, id: ObjectId) -> u64 {
        let mut o = self.objects.remove(&id).expect("only this chain changes the slot");
        self.stats.payload_bytes -= o.payload.len() as u64;
        o.version += 1;
        let key = o.key().to_vec();
        o.payload = Vec::new();
        let lsn = o.log(&mut self.wal, RecType::Delete, id, 0);
        self.index.remove(&key, id, lsn);
        self.open.remove(&id);
        lsn
    }

    /// First what may be served, then what arrived here, and only then what waited for either.
    pub(super) fn judge_map(&mut self) {
        self.judge_all();
        self.activate();
    }

    /// A staged slot is this group's once the map says so: only the commit of its move makes it say that.
    pub(super) fn activate(&mut self) {
        let Some(h) = self.home.as_ref().filter(|_| !self.is_standby()) else { return };
        let arrived = |s: &SlotState| {
            let a = h.map.arrived[usize::from(s.slot)];
            s.phase == STAGED && h.owns(s.slot) && h.map.epoch >= s.epoch && (a.by == 0 || a.by == s.by)
        };
        let ready: Vec<_> = self.states.keys().filter_map(|&s| Some(self.state(s)?.0)).filter(arrived).collect();
        for s in ready {
            self.write_state(SlotState { phase: ACTIVE, ..s });
            eprintln!("snc: shard {}: slot {} active here (move {:x}, epoch {})", self.id, s.slot, s.by, s.epoch);
            trace::emit(format_args!("slot_active slot={} move={:x} epoch={}", s.slot, s.by, s.epoch));
            self.resume_slot(s.slot);
        }
    }

    /// Those of its objects that have something unfinished send it again, as they did not while it was not served.
    fn resume_slot(&mut self, slot: u16) {
        if self.home.as_ref().is_some_and(|h| h.serves(slot)) {
            self.resuming.extend(self.open.keys().filter(|id| id.slot() == slot));
        }
    }

    fn owns_slot(&self, slot: u16) -> bool {
        self.home.as_ref().is_none_or(|h| h.owns(slot))
    }
}

pub(super) type States = BTreeMap<u16, ObjectId>;
