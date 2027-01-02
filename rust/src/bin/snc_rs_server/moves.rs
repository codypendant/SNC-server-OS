//! The requests by which snc_ctl moves a slot (tools/migrate.h, docs/MIGRATION.md), each on its connection's own thread:
//! a seal and a stage wait for what they write to be durable.

use std::fmt::Write as _;
use std::str::SplitAsciiWhitespace;
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed},
};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::lease::FIRST_BLOCK_LEASE;
use snc_core::slot::SEALED;
use snc_core::trace;
use snc_core::{Chain, Image, Limits, ObjectId, Progress, Report, SLOTS, Status, Step};

use crate::plane::Plane;
use crate::worker::Desk;

const DURABLE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
pub struct Settings {
    /// None: a stage is one turn of the shard.
    pub turns: Option<Limits>,
}

/// Where the next last stage here stops (tests).
#[derive(Clone, Copy)]
struct Halt {
    step: Step,
    turn: u64,
    /// None: the process ends.
    hold: Option<Duration>,
}

const STEPS: [(&str, Step); 7] = [
    ("admit", Step::Admit),
    ("check", Step::Check),
    ("put", Step::Put),
    ("scan", Step::Scan),
    ("drop", Step::Drop),
    ("stage", Step::Stage),
    ("reply", Step::Done),
];

pub struct Moves {
    pub desks: Arc<[Desk]>,
    pub plane: Arc<Plane>,
    pub progress: Arc<Progress>,
    pub settings: Settings,
    halt: Mutex<Option<Halt>>,
    stopping: AtomicBool,
}

/// What did not work, for the one who asked: "NO ...".
type No = String;

fn bad() -> No {
    "bad request".into()
}

impl Moves {
    pub fn new(desks: Arc<[Desk]>, plane: Arc<Plane>, progress: Arc<Progress>, settings: Settings) -> Moves {
        Moves { desks, plane, progress, settings, halt: Mutex::default(), stopping: AtomicBool::new(false) }
    }

    /// Nothing is held any longer.
    pub fn stop(&self) {
        self.stopping.store(true, Relaxed);
    }

    /// `what`: the request after "MOVE ". `role`: what this node is now.
    pub fn answer(&self, what: &str, role: impl Fn() -> char) -> String {
        self.run(&mut what.split_ascii_whitespace(), role).unwrap_or_else(|no| format!("NO {no}"))
    }

    fn run(&self, words: &mut SplitAsciiWhitespace, role: impl Fn() -> char) -> Result<String, No> {
        let verb = words.next().unwrap_or_default();
        match verb {
            "ROLE" => return Ok(format!("ROLE {} {} {:x}", role(), self.plane.epoch(), self.lineage())),
            "REFRESH" => {
                self.plane.refresh();
                return Ok(format!("OK {}", self.plane.epoch()));
            }
            "STATES" => return Ok(self.states()),
            _ => {}
        }
        let slot = number(words).filter(|&s| usize::from(s) < SLOTS).ok_or_else(bad)?;
        match verb {
            "INFO" => Ok(format!("INFO {}", self.report(slot))),
            "HAVE" => Ok(format!("HAVE{}", encode(&self.desk(slot).ask(move |s| s.shard.images(slot))))),
            "SEAL" => self.seal(slot, words),
            "UNSEAL" => self.unseal(slot),
            "EXPORT" => self.export(slot, words),
            "STAGE" => self.stage(slot, words),
            "ACTIVATE" => {
                self.plane.refresh();
                let r = self.desk(slot).ask(move |s| s.shard.report(slot));
                Ok(format!("{} {}", if r.serving { "OK" } else { "NO" }, self.text(&r)))
            }
            _ => Err("unknown request".into()),
        }
    }

    fn desk(&self, slot: u16) -> &Desk {
        &self.desks[usize::from(slot) % self.desks.len()]
    }

    fn lineage(&self) -> u64 {
        self.progress.lineage.load(Relaxed)
    }

    fn report(&self, slot: u16) -> String {
        self.text(&self.desk(slot).ask(move |s| s.shard.report(slot)))
    }

    fn text(&self, r: &Report) -> String {
        let (s, a) = (&r.state, r.arrived);
        format!(
            "{} {} {:x} {} {} {} {} {} {} {} {} {} flags={} proof={} arrived={:x}:{} authority={:x}",
            s.phase,
            s.group,
            s.by,
            s.epoch,
            s.count,
            s.digest,
            u8::from(r.durable),
            u8::from(r.serving),
            r.map_group,
            r.map_epoch,
            r.live.0,
            r.live.1,
            s.flags,
            r.proof,
            a.by,
            a.epoch,
            self.lineage()
        )
    }

    /// The answer to a request that changes the slot.
    fn outcome(&self, slot: u16, r: Result<(), Status>) -> Result<String, No> {
        let report = self.report(slot);
        r.map(|()| format!("OK {report}")).map_err(|why| format!("{} {report}", name(why)))
    }

    fn states(&self) -> String {
        let mut all: Vec<Report> = self.desks.iter().flat_map(|d| d.ask(|s| s.shard.slot_states())).collect();
        all.sort_by_key(|r| r.state.slot);
        let mut out = format!("STATES {}", all.len());
        for r in all {
            let s = r.state;
            let _ = write!(out, " {}:{}:{}:{:x}:{}:{}", s.slot, s.phase, s.flags, s.by, s.epoch, u8::from(r.durable));
        }
        out
    }

    fn durable(&self, slot: u16, lsn: u64) -> Result<(), Status> {
        let from = Instant::now();
        while !self.desk(slot).ask(move |s| s.shard.settled_at(lsn))? {
            if from.elapsed() > DURABLE {
                return Err(Status::Overloaded);
            }
            sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    /// A request for a move that is over, or at another step, comes from someone who was overtaken. The groups also refuse
    /// what is older than they know; this keeps a move that was given up from leaving a seal behind.
    fn current(&self, slot: u16, by: u64, state: &str) -> Result<(), No> {
        let p = self.plane.sync_move()?;
        let now = p.under_way.as_ref().is_some_and(|m| m.id == by && m.slot == slot && m.state == state);
        now.then_some(()).ok_or_else(|| "not the step of the move in progress".into())
    }

    /// Both groups take their leases from one authority, or an ID could be in both.
    fn same(&self, peer: u64) -> Result<(), Status> {
        let own = self.lineage();
        if own != 0 && own == peer { Ok(()) } else { Err(Status::Lineage) }
    }

    fn seal(&self, slot: u16, words: &mut SplitAsciiWhitespace) -> Result<String, No> {
        let (by, to, epoch) = (hex(words), number(words), number(words));
        let (Some(by), Some(to), Some(epoch), Some(peer)) = (by, to, epoch, authority(words)) else {
            return Err(bad());
        };
        self.current(slot, by, "prepared")?;
        let sealed = self.same(peer).and_then(|()| {
            let from = Instant::now();
            let lsn = self.desk(slot).ask(move |s| s.shard.seal(slot, by, to, epoch));
            let ran = from.elapsed();
            let done = lsn.and_then(|lsn| self.durable(slot, lsn));
            trace::emit(format_args!(
                "seal slot={slot} move={by:x} on_shard_ms={:.1} wait_lsn_ms={:.1} status={}",
                ms(ran),
                ms(from.elapsed() - ran),
                name(done.err().unwrap_or(Status::Ok))
            ));
            done
        });
        self.outcome(slot, sealed)
    }

    /// Only when no commit of its move can ever be chosen: by the newest placement the slot is this group's, and that move
    /// is not under way.
    fn unseal(&self, slot: u16) -> Result<String, No> {
        let r = self.desk(slot).ask(move |s| s.shard.report(slot));
        let (is_sealed, by) = (r.state.phase == SEALED, r.state.by);
        if !is_sealed {
            return Ok(format!("OK {}", self.text(&r)));
        }
        let p = self.plane.sync()?;
        if u16::from(p.slots[usize::from(slot)]) != self.plane.group {
            return Err("the slot is another group's".into());
        }
        if p.under_way.is_some_and(|m| m.id == by) {
            return Err("its move is in progress".into());
        }
        let lsn = self.desk(slot).ask(move |s| s.shard.unseal(slot, by));
        self.outcome(slot, lsn.and_then(|lsn| self.durable(slot, lsn)))
    }

    fn export(&self, slot: u16, words: &mut SplitAsciiWhitespace) -> Result<String, No> {
        let (by, last) = (hex(words), number::<i32>(words));
        let (Some(by), Some(last), Some(have)) = (by, last, decode(words)) else { return Err(bad()) };
        let last = last != 0;
        let out = || {
            if self.lineage() == 0 {
                return Err(Status::Lineage);
            }
            if last {
                // Nobody sees the slot as it was sealed before the seal stays.
                let lsn = self.desk(slot).ask(move |s| s.shard.sealed_at(slot, by));
                self.durable(slot, lsn)?;
            }
            let (from, had) = (Instant::now(), have.len());
            let out = self.desk(slot).ask(move |s| s.shard.export(slot, by, last, &have));
            trace::emit(format_args!(
                "export slot={slot} move={by:x} final={} have={had} out={} on_shard_ms={:.1} status={}",
                u8::from(last),
                out.as_ref().map_or(0, |o| o.0.len()),
                ms(from.elapsed()),
                name(*out.as_ref().err().unwrap_or(&Status::Ok))
            ));
            out
        };
        let (images, (count, digest)) = out().map_err(name)?;
        Ok(format!("OBJS {count} {digest} authority={:x}{}", self.lineage(), encode(&images)))
    }

    fn stage(&self, slot: u16, words: &mut SplitAsciiWhitespace) -> Result<String, No> {
        let since = Instant::now();
        let (by, from, epoch, peer) = (hex(words), number(words), number(words), authority(words));
        let (last, count, digest) = (number::<i32>(words), number(words), number(words));
        let (Some(by), Some(from), Some(epoch), Some(peer)) = (by, from, epoch, peer) else { return Err(bad()) };
        let (Some(last), Some(count), Some(digest), Some(images)) = (last, count, digest, decode(words)) else {
            return Err(bad());
        };
        let last = last != 0;
        let decoded = since.elapsed();
        let current = self.current(slot, by, if last { "sealed" } else { "prepared" });
        trace::emit(format_args!(
            "move_stage_req slot={slot} final={} objs={} decode_ms={:.1} control_check_ms={:.1} current={}",
            u8::from(last),
            images.len(),
            ms(decoded),
            ms(since.elapsed() - decoded),
            u8::from(current.is_ok())
        ));
        current?;
        let p = &self.progress;
        if p.record.asked.load(Relaxed) && !p.record.is_named(p.term.load(Acquire)) {
            return Err("the witnesses have not recorded this group's primary yet".into());
        }
        // Another authority may have minted an ID from before the blocks as well.
        if self.same(peer).is_err() || images.iter().any(|i| i.id.lease() < FIRST_BLOCK_LEASE) {
            return self.outcome(slot, Err(Status::Lineage));
        }
        let c = Chain::new((slot, by, from, epoch), last.then_some((count, digest)), images);
        let (c, done) = self.chain(c);
        if done.is_err() {
            return self.outcome(slot, done);
        }
        let r = self.desk(slot).ask(move |s| s.shard.report_state(slot));
        Ok(format!("OK {}", self.text(&Report { live: c.live, ..r })))
    }

    /// Turn by turn, so that the shard serves others in between.
    fn chain(&self, mut c: Chain) -> (Chain, Result<(), Status>) {
        let (from, slot, objs) = (Instant::now(), c.slot, c.images.len());
        let (by, last) = (c.by, u8::from(c.last));
        trace::emit(format_args!(
            "stage_begin slot={slot} move={by:x} final={last} objs={objs} shard={}",
            usize::from(slot) % self.desks.len()
        ));
        let most = self.settings.turns;
        let mut turns = [0u64; Step::Done as usize + 1];
        let (mut took, mut high, mut waits) = (Vec::new(), 0, 0);
        let mut run = |c: &mut Chain| -> Result<(), Status> {
            loop {
                let step = c.step;
                if c.last {
                    self.halt_at(step, turns[step as usize]);
                }
                let mut moved = std::mem::take(c);
                let (back, status, time) = self.desk(slot).ask(move |s| {
                    let from = Instant::now();
                    let whole = Limits { time: Duration::MAX, bytes: u64::MAX, window: u64::MAX };
                    let mut status = s.shard.stage(&mut moved, &most.unwrap_or(whole));
                    if most.is_none() && status == Status::Ok && moved.step != Step::Done {
                        status = s.shard.stage(&mut moved, &whole);
                    }
                    (moved, status, from.elapsed())
                });
                *c = back;
                if step != Step::Admit || most.is_none() {
                    turns[step as usize] += 1;
                    took.push(time);
                    trace::emit(format_args!(
                        "stage_unit slot={slot} move={by:x} final={last} phase={} unit_us={} put={} dropped={} \
                         pending={} status={}",
                        STEPS.iter().find(|s| s.1 == step).map_or("admit", |s| s.0),
                        time.as_micros(),
                        c.put,
                        c.dropped,
                        c.unsynced(),
                        name(status)
                    ));
                }
                if status != Status::Ok {
                    return Err(status);
                }
                high = high.max(c.unsynced());
                if c.step == Step::Done {
                    return self.durable(slot, c.lsn);
                }
                if let Some(most) = most.filter(|m| c.unsynced() > m.window) {
                    waits += 1;
                    self.durable(slot, c.until(most.window))?;
                }
            }
        };
        let done = run(&mut c);
        if c.step != Step::Done {
            c = self.desk(slot).ask(move |s| {
                s.shard.stage_over(&mut c);
                c
            });
        }
        if c.last {
            if done.is_ok() {
                self.halt_at(Step::Done, 0);
            }
            // One that was not reached must not stop another move.
            *self.halt.lock().unwrap() = None;
        }
        if c.last && !took.is_empty() {
            took.sort();
            let at = |p: usize| ms(took[(took.len() * p / 100).min(took.len() - 1)]);
            let [_, check, put, scan, drop, stage, ..] = turns;
            eprintln!(
                "snc: stage_chain slot={slot} move={:x} objs={objs} status={} units={} (check {check} put {put} scan \
                 {scan} drop {drop} stage {stage}) unit_ms p50={:.3} p95={:.3} p99={:.3} max={:.3} put={} dropped={} \
                 bytes={} window_hw={high} window_waits={waits} shard_ms={:.1} chain_ms={:.1}",
                c.by,
                done.err().map_or("OK".into(), name),
                took.len(),
                at(50),
                at(95),
                at(99),
                at(100),
                c.put,
                c.dropped,
                c.bytes,
                ms(took.iter().sum()),
                ms(from.elapsed())
            );
        }
        trace::emit(format_args!(
            "stage_end slot={slot} move={by:x} final={last} objs={objs} units={} max_unit_ms={:.3} chain_ms={:.1} \
             status={}",
            took.len(),
            took.iter().max().map_or(0.0, |&d| ms(d)),
            ms(from.elapsed()),
            name(done.err().unwrap_or(Status::Ok))
        ));
        (c, done)
    }

    fn halt_at(&self, step: Step, turn: u64) {
        let here = |h: &mut Halt| h.step == step && h.turn == turn;
        let Some(h) = self.halt.lock().unwrap().take_if(here) else { return };
        let name = STEPS.iter().find(|s| s.1 == step).map_or("", |s| s.0);
        let Some(hold) = h.hold else {
            eprintln!("debug: stage chain crash before {name} unit {turn}");
            std::process::exit(9)
        };
        eprintln!("debug: stage chain held (up to {} ms) before {name} unit {turn}", hold.as_millis());
        let from = Instant::now();
        while from.elapsed() < hold && !self.stopping.load(Relaxed) {
            sleep(Duration::from_millis(1));
        }
    }

    /// DEBUG MOVE-STOP.
    pub fn halt(&self, what: &str) -> String {
        let parsed = || {
            let mut words = what.split_ascii_whitespace();
            let (name, turn, how) = (words.next()?, number::<u32>(&mut words)?, words.next()?);
            let step = STEPS.iter().find(|s| s.0 == name)?.1;
            let hold = match how.strip_prefix("hold:") {
                Some(ms) => Some(Duration::from_millis(ms.parse().ok().filter(|&ms: &u64| ms <= 600_000)?)),
                None if how == "crash" => None,
                None => return None,
            };
            Some((Halt { step, turn: turn.into(), hold }, format!("{name} unit {turn} {how}")))
        };
        let Some((halt, said)) = parsed() else {
            return "NO DEBUG MOVE-STOP <admit|check|put|scan|drop|stage|reply> <unit> hold:MS|crash".into();
        };
        *self.halt.lock().unwrap() = Some(halt);
        crate::say(format_args!("debug: move stop at {said}"));
        "OK".into()
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// As C++ writes it: E_NOT_FOUND.
fn name(s: Status) -> String {
    if s == Status::Ok {
        return "OK".into();
    }
    let words = format!("{s:?}");
    let parts = words.chars().flat_map(|c| [c.is_uppercase().then_some('_'), Some(c.to_ascii_uppercase())]);
    std::iter::once('E').chain(parts.flatten()).collect()
}

fn number<T: std::str::FromStr>(words: &mut SplitAsciiWhitespace) -> Option<T> {
    words.next()?.parse().ok()
}

fn hex(words: &mut SplitAsciiWhitespace) -> Option<u64> {
    u64::from_str_radix(words.next()?, 16).ok()
}

/// Named, so that a request in the form from before it is not read as another.
fn authority(words: &mut SplitAsciiWhitespace) -> Option<u64> {
    let digits = words.next()?.strip_prefix("authority=")?;
    let small = digits.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    u64::from_str_radix(digits, 16).ok().filter(|_| small && digits.len() <= 16)
}

/// " N OBJECT...", each ID:VERSION:TYPE:SCHEMA:CRC:PAYLOAD, where "-" is a payload that is not sent and "~" an empty one.
fn encode(images: &[Image]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let bytes: usize = images.iter().map(|i| i.payload.as_ref().map_or(0, Vec::len)).sum();
    let mut out = String::with_capacity(16 + 80 * images.len() + 2 * bytes);
    let _ = write!(out, " {}", images.len());
    for i in images {
        let _ = write!(out, " {}:{}:{}:{}:{}:", i.id, i.version, i.type_id, i.schema_ver, i.crc);
        match &i.payload {
            None => out.push('-'),
            Some(p) if p.is_empty() => out.push('~'),
            Some(p) => out.extend(p.iter().flat_map(|b| [b >> 4, b & 15]).map(|d| char::from(HEX[usize::from(d)]))),
        }
    }
    out
}

fn decode(words: &mut SplitAsciiWhitespace) -> Option<Vec<Image>> {
    let n: u64 = words.next().filter(|n| n.len() <= 19 && n.bytes().all(|c| c.is_ascii_digit()))?.parse().ok()?;
    // Nothing is set aside for a count that the line does not hold.
    (0..n).map(|_| image(words.next()?)).collect()
}

fn image(text: &str) -> Option<Image> {
    let mut f = text.split(':');
    let mut next = || f.next();
    let id: ObjectId = next()?.parse().ok()?;
    let (version, type_id) = (next()?.parse().ok()?, next()?.parse().ok()?);
    let (schema_ver, crc) = (next()?.parse().ok()?, next()?.parse().ok()?);
    let payload = match next()? {
        "-" => None,
        "~" => Some(Vec::new()),
        "" => return None, // cut off
        hex => Some(bytes(hex)?),
    };
    next().is_none().then_some(Image { id, version, type_id, schema_ver, crc, payload })
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let pairs = hex.as_bytes().chunks(2);
    pairs.map(|p| Some(digit(p[0])? << 4 | digit(*p.get(1)?)?)).collect()
}

/// How many numbered requests were run and not answered (tests).
pub static DROPPED: AtomicU64 = AtomicU64::new(0);
pub static DROPS: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_cut_before_its_payload_is_none() {
        let read = |payload| image(&format!("0000000000000007-0000000000000001:1:256:1:77:{payload}"));
        assert_eq!(
            ["-", "~", "00", "", "0", "00:"].map(|p| read(p).is_some()),
            [true, true, true, false, false, false]
        );
    }

    #[test]
    fn every_status_has_the_name_of_c() {
        use Status::*;
        let all = [
            Ok,
            NotFound,
            TypeMismatch,
            UnknownOp,
            BadArgs,
            VersionConflict,
            App,
            TooLarge,
            Overloaded,
            Standby,
            Stale,
            ReplayedOld,
            NotOwner,
            Moved,
            Fenced,
            Migrating,
            Lineage,
            SessionExpired,
        ];
        let of = |file: &str| std::fs::read_to_string(format!("{}/../{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let (types, names) = (of("include/snc/types.h"), of("src/core/object_id.cpp"));
        let list = types.split("enum class Status : u16 {").nth(1).unwrap().split("};").next().unwrap();
        let cxx: Vec<_> = list.lines().filter_map(|l| l.split("//").next().unwrap().split([',', '=']).next()).collect();
        let cxx: Vec<_> = cxx.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
        for s in all {
            assert_eq!(name(s), cxx[s as usize]);
            assert!(names.contains(&format!("case Status::{0}: return \"{0}\";", name(s))), "{s:?}");
        }
    }
}
