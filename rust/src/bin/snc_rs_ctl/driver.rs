//! Runs a slot's move (docs/MIGRATION.md; tools/migrate.h Driver). It keeps nothing of its own: how far the move is, the
//! placement and the two groups say, and each step may be done twice. So one that dies anywhere is replaced by another.

use std::collections::BTreeMap;
use std::fmt::Arguments;
use std::net::SocketAddrV4;
use std::str::SplitAsciiWhitespace;
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::SLOTS;
use snc_core::cluster::Arrival;
use snc_core::control::{Members, ask_sync, change, sync};
use snc_core::placement::{Move, Placement};
use snc_core::slot::{ACTIVE, SEALED, STAGED};
use snc_core::trace;
use snc_core::witness::complain;
use snc_core::witness::kept::Kept;
use snc_core::witness::net::resolve;

const PATIENCE: Duration = Duration::from_secs(60);
const ANSWER: Duration = Duration::from_secs(15);
/// How often a source may be seen serving what it sealed before the move is given up.
const SERVING: u32 = 3;
/// How often the destination may hold something newer than the sealed source.
const CONFLICTS: u32 = 3;
/// 1, 2, 4, 8, 8 and 8 s apart.
const AGAIN: u32 = 6;

/// A primary, and whose leases it mints from.
struct Primary {
    at: SocketAddrV4,
    authority: u64,
}

enum Next {
    /// Look again.
    On,
    /// After a pause.
    Later(String),
    Ends(String),
}
use Next::{Ends, Later, On};

/// What a step cannot go past: the move is given up, or tried again.
type Step = Result<Next, Next>;

/// What a group says about a slot.
struct Report {
    phase: u8,
    by: u64,
    durable: bool,
    serving: bool,
}

/// What a group has on record about a slot.
#[derive(Clone, Copy)]
struct Record {
    phase: u8,
    flags: u16,
    by: u64,
    epoch: u64,
    durable: bool,
}

pub struct Driver {
    from: Members,
    nodes: BTreeMap<SocketAddrV4, Kept>,
    since: Instant,
    v2: bool,
    /// Objects in one request ahead of the seal.
    pub chunk: usize,
    /// As if it had died after that step (tests).
    pub stop_after: Option<String>,
    serving: u32,
    conflicts: u32,
    /// What the gate waited for last.
    waited: String,
    /// Why this one gave the move up.
    aborted: Option<String>,
}

fn pause() {
    sleep(Duration::from_millis(50));
}

fn or_silence(said: &str) -> &str {
    if said.is_empty() { "no answer" } else { said }
}

/// "N OBJECT...", each ID:VERSION:TYPE:SCHEMA:CRC:PAYLOAD. What is in them is for the nodes to judge.
fn objects<'a>(words: &mut SplitAsciiWhitespace<'a>) -> Option<Vec<&'a str>> {
    let n: u64 = words.next().filter(|n| n.len() <= 19 && n.bytes().all(|c| c.is_ascii_digit()))?.parse().ok()?;
    (0..n).map(|_| words.next().filter(|o| o.split(':').count() == 6)).collect()
}

fn list<'a>(all: impl ExactSizeIterator<Item = &'a str>, tail: &str) -> String {
    let n = all.len().to_string();
    all.fold(n, |line, o| line + " " + o + tail)
}

impl Driver {
    pub fn new(from: Members, v2: bool) -> Driver {
        Driver {
            from,
            nodes: BTreeMap::new(),
            since: Instant::now(),
            v2,
            chunk: 8,
            stop_after: None,
            serving: 0,
            conflicts: 0,
            waited: String::new(),
            aborted: None,
        }
    }

    fn note(&self, what: Arguments) {
        complain(format_args!("[{:8.3}] {what}", self.since.elapsed().as_secs_f64()));
        trace::emit(format_args!("driver {:.200}", what.to_string()));
    }

    fn stops(&self, step: &str) -> Result<(), Next> {
        if self.stop_after.as_deref() == Some(step) { Err(Ends(format!("STOPPED {step}"))) } else { Ok(()) }
    }

    /// "" without an answer.
    fn ask(&mut self, at: SocketAddrV4, line: &str) -> String {
        let since = Instant::now();
        let said = self.nodes.entry(at).or_insert_with(|| Kept::new(at)).ask(line.as_bytes(), ANSWER);
        let ok = u8::from(said.is_ok());
        let said = String::from_utf8_lossy(&said.unwrap_or_default()).into_owned();
        trace::emit(format_args!(
            "driver_ask port={} req={:.32} bytes={} ok={ok} ms={:.1} reply_bytes={} reply={said:.40}",
            at.port(),
            line.strip_prefix("MOVE ").unwrap_or(line),
            line.len(),
            since.elapsed().as_secs_f64() * 1e3,
            said.len()
        ));
        said
    }

    /// The admin ports of those nodes, each with its ID.
    fn admins(p: &Placement, nodes: impl Iterator<Item = u32>) -> Vec<(u32, SocketAddrV4)> {
        let at = |id| {
            let n = p.node(id);
            Some((id, SocketAddrV4::new(resolve(&n.host).filter(|_| n.admin_port != 0)?, n.admin_port)))
        };
        nodes.filter_map(at).collect()
    }

    fn members(p: &Placement, group: u16) -> Vec<(u32, SocketAddrV4)> {
        Self::admins(p, p.groups[usize::from(group)].seats.iter().map(|s| s.node))
    }

    fn primary(&mut self, p: &Placement, group: u16) -> Result<Primary, String> {
        for (_, at) in Self::members(p, group) {
            if let Some(more) = self.ask(at, "MOVE ROLE").strip_prefix("ROLE p") {
                let authority = more.split_ascii_whitespace().nth(1).and_then(|a| u64::from_str_radix(a, 16).ok());
                return Ok(Primary { at, authority: authority.unwrap_or(0) });
            }
        }
        Err(format!("no primary answers in group {group}"))
    }

    fn report(&mut self, at: SocketAddrV4, slot: u16) -> Option<Report> {
        let said = self.ask(at, &format!("MOVE INFO {slot}"));
        let words = said.strip_prefix("INFO ")?.split_ascii_whitespace();
        let number = |(i, w)| u64::from_str_radix(w, if i == 2 { 16 } else { 10 }).ok();
        let n = words.take(12).enumerate().map(number).collect::<Option<Vec<_>>>().filter(|n| n.len() == 12)?;
        Some(Report { phase: n[0] as u8, by: n[2], durable: n[6] != 0, serving: n[7] != 0 })
    }

    fn change(&self, at: u64, next: &Placement, what: Arguments) -> String {
        let said = change(&self.from, at, next);
        self.note(format_args!("{what}: {said}"));
        said
    }

    fn refresh(&mut self, p: &Placement) {
        for (_, at) in Self::admins(p, p.nodes.iter().map(|n| n.id)) {
            self.ask(at, "MOVE REFRESH");
        }
    }

    /// Moves the slot to group `to`, or goes on with that move of it.
    pub fn run(&mut self, slot: u16, to: u16) -> String {
        let end = Instant::now() + PATIENCE;
        let (mut mine, mut why, mut state) = (false, String::new(), "none");
        while Instant::now() < end {
            let (version, p) = match sync(&self.from, ask_sync) {
                Ok(newest) => newest,
                Err(no) => {
                    why = no;
                    pause();
                    continue;
                }
            };
            why.clear();
            state = p.under_way.as_ref().map_or("none", |m| m.state);
            let next = match &p.under_way {
                None => {
                    let owner = u16::from(p.slots[usize::from(slot)]);
                    if mine || owner == to {
                        self.settle_owner(&p, slot, end);
                        let aborted = || self.aborted.as_ref().map_or("ABORTED".into(), |why| format!("ABORTED {why}"));
                        return if owner == to { "DONE".into() } else { aborted() };
                    }
                    self.prepare(version, &p, slot, to, &mut mine)
                }
                Some(m) if m.slot != slot || m.to != to => {
                    return format!("BUSY move {:016x} of slot {}", m.id, m.slot);
                }
                Some(m) => {
                    mine = true;
                    match m.state {
                        "prepared" => self.copy_and_seal(version, &p, m),
                        "sealed" => self.stage(version, &p, m),
                        "staged" => self.commit(version, &p, m),
                        _ => self.activate(version, &p, m),
                    }
                }
            };
            match next.unwrap_or_else(|next| next) {
                On => {}
                Later(no) => {
                    why = no;
                    pause();
                }
                Ends(said) => return said,
            }
        }
        let why = if why.is_empty() { "deadline" } else { &why };
        format!("STUCK {why} (after {} s, move state {state})", PATIENCE.as_secs())
    }

    /// Gives up the move of the slot if it has not committed. Either way its owner then serves it.
    pub fn abort(&mut self, slot: u16) -> String {
        let end = Instant::now() + PATIENCE;
        let (mut did, mut why) = (false, String::new());
        while Instant::now() < end {
            let (version, p) = match sync(&self.from, ask_sync) {
                Ok(newest) => newest,
                Err(no) => {
                    why = no;
                    pause();
                    continue;
                }
            };
            why.clear();
            let Some(m) = p.under_way.as_ref().filter(|m| m.slot == slot) else {
                self.settle_owner(&p, slot, end);
                return if did { "ABORTED" } else { "NONE" }.into();
            };
            if m.state == "committed" {
                return "NO committed".into();
            }
            let without = Placement { under_way: None, ..p.clone() };
            if self.change(version, &without, format_args!("abort move {:016x} ({})", m.id, m.state)) == "OK" {
                did = true;
                if let Err(Ends(said)) = self.stops("aborted") {
                    return said;
                }
            }
        }
        format!("STUCK {why}")
    }

    fn prepare(&mut self, version: u64, p: &Placement, slot: u16, to: u16, mine: &mut bool) -> Step {
        if usize::from(to) >= p.groups.len() {
            return Ok(Ends(format!("STUCK no group {to}")));
        }
        let from = u16::from(p.slots[usize::from(slot)]);
        let (a, b) = self.both(p, from, to)?;
        // Before anything is on record (docs/AFR_SPACE_LINEAGE.md 4).
        let (a, b) = (a.authority, b.authority);
        if a == 0 || a != b {
            let why = format!("REFUSED lineage: group {from} on authority {a:016x}, group {to} on {b:016x}");
            return Ok(Ends(why));
        }
        // The version that this is chosen at, if it is.
        let m = Move { id: version + 1, slot, from, to, epoch: p.epoch + 1, state: "prepared" };
        let what = format!("prepare move {:016x}", m.id);
        if self.change(version, &Placement { under_way: Some(m), ..p.clone() }, format_args!("{what}")) == "OK" {
            *mine = true;
            self.stops("prepared")?;
        }
        Ok(On)
    }

    fn both(&mut self, p: &Placement, from: u16, to: u16) -> Result<(Primary, Primary), Next> {
        Ok((self.primary(p, from).map_err(Later)?, self.primary(p, to).map_err(Later)?))
    }

    fn advance(&self, version: u64, p: &Placement, m: &Move, to: &'static str) -> Step {
        let next = Placement { under_way: Some(Move { state: to, ..m.clone() }), ..p.clone() };
        if self.change(version, &next, format_args!("move {:016x} -> {to}", m.id)) == "OK" {
            self.stops(to)?;
        }
        Ok(On)
    }

    /// Before its commit. `run` then has the owner serve the slot again.
    fn give_up(&mut self, version: u64, p: &Placement, m: &Move, why: &str) -> Next {
        let without = Placement { under_way: None, ..p.clone() };
        if self.change(version, &without, format_args!("abort move {:016x} ({why})", m.id)) == "OK" {
            self.aborted = Some(why.into());
        }
        On
    }

    /// For a request that was refused: it is asked again, unless the two groups can never go together.
    fn refused(&mut self, version: u64, p: &Placement, m: &Move, why: String) -> Next {
        if why.contains("NO E_LINEAGE") { self.give_up(version, p, m, &why) } else { Later(why) }
    }

    /// What the source has of the slot and the destination lacks: the count and digest of all, and "N OBJECT...".
    fn difference(&mut self, m: &Move, src: &Primary, dst: &Primary, last: bool) -> Result<String, String> {
        let said = self.ask(dst.at, &format!("MOVE HAVE {}", m.slot));
        let have = said.strip_prefix("HAVE ").and_then(|s| objects(&mut s.split_ascii_whitespace()));
        let have = have.ok_or_else(|| format!("destination HAVE: {}", or_silence(&said)))?;
        let bare = have.iter().map(|o| o.rsplit_once(':').map_or("", |(head, _)| head));
        let line = format!("MOVE EXPORT {} {:016x} {} {}", m.slot, m.id, u8::from(last), list(bare, ":-"));
        let said = self.ask(src.at, &line);
        let parsed = || {
            let rest = said.strip_prefix("OBJS ")?;
            let authority = rest.split_ascii_whitespace().nth(2)?.strip_prefix("authority=")?;
            Some((u64::from_str_radix(authority, 16).ok()?, rest))
        };
        let (authority, rest) = parsed().ok_or_else(|| format!("source EXPORT: {}", or_silence(&said)))?;
        if authority != src.authority {
            return Err(format!(
                "source EXPORT: NO E_LINEAGE (answered on authority {authority:016x}, ROLE reported {:016x})",
                src.authority
            ));
        }
        Ok(rest.into())
    }

    /// Sent again when the answer is lost, or the destination is still at it: a new comparison would only wait behind that
    /// (docs/MIGRATION_STAGING.md 18).
    fn send(&mut self, dst: &Primary, line: &str, what: &str) -> String {
        let mut wait = 1;
        for left in (0..=AGAIN).rev() {
            let said = self.ask(dst.at, line);
            if left == 0 || !(said.is_empty() || said.starts_with("NO E_OVERLOADED")) {
                return said;
            }
            let how = if said.is_empty() { "no answer" } else { "E_OVERLOADED" };
            self.note(format_args!("{what}: {how}, again in {wait} s"));
            sleep(Duration::from_secs(wait));
            wait = (wait * 2).min(8);
            if !self.ask(dst.at, "MOVE ROLE").starts_with("ROLE p") {
                return said;
            }
        }
        unreachable!("the last one is returned")
    }

    /// The slot takes writes while it is copied, and none once it is sealed.
    fn copy_and_seal(&mut self, version: u64, p: &Placement, m: &Move) -> Step {
        let (src, dst) = self.both(p, m.from, m.to)?;
        let head = format!("{} {:016x}", m.slot, m.id);
        let diff = self.difference(m, &src, &dst, false).map_err(|why| self.refused(version, p, m, why))?;
        let all = objects(&mut skip(&diff, 3)).ok_or_else(|| Later(format!("source EXPORT: OBJS {diff}")))?;
        let all: Vec<_> = all.into_iter().filter(|o| !o.ends_with(":-")).collect();
        let (mut sent, half) = (0, all.len() / 2);
        for part in all.chunks(self.chunk) {
            let objects = list(part.iter().copied(), "");
            let line =
                format!("MOVE STAGE {head} {} {} authority={:x} 0 0 0 {objects}", m.from, m.epoch, src.authority);
            let said = self.send(&dst, &line, "copy ahead");
            if !said.starts_with("OK") {
                let why = format!("destination STAGE: {}", or_silence(&said));
                return Err(self.refused(version, p, m, why));
            }
            if sent < half && sent + self.chunk >= half {
                self.stops("copying")?;
            }
            sent += self.chunk;
        }
        if all.len() < 2 {
            self.stops("copying")?;
        }
        self.note(format_args!("copied {} objects ahead of the seal", all.len()));
        self.stops("copied")?;
        let said = self.ask(src.at, &format!("MOVE SEAL {head} {} {} authority={:x}", m.to, m.epoch, dst.authority));
        self.note(format_args!("seal: {said}"));
        if !said.starts_with("OK") {
            return Err(self.refused(version, p, m, format!("source SEAL: {}", or_silence(&said))));
        }
        self.advance(version, p, m, "sealed")
    }

    /// The destination gets exactly what was sealed.
    fn stage(&mut self, version: u64, p: &Placement, m: &Move) -> Step {
        let (src, dst) = self.both(p, m.from, m.to)?;
        // That copy is of the sealed slot, whoever is the source's primary now (docs/MIGRATION_FAIL_CLOSED.md 5a).
        if self.report(dst.at, m.slot).is_some_and(|r| r.phase == STAGED && r.by == m.id && r.durable) {
            self.note(format_args!("destination already staged for move {:016x}", m.id));
            return self.advance(version, p, m, "staged");
        }
        // A promoted standby that never had the seal: no last copy can come from it (5c).
        if self.report(src.at, m.slot).is_some_and(|r| r.phase != SEALED || r.by != m.id) {
            return Ok(self.give_up(version, p, m, "the source's primary holds no seal for this move"));
        }
        let diff = self.difference(m, &src, &dst, true).map_err(|why| self.refused(version, p, m, why))?;
        let whole = || {
            let (count, rest) = diff.split_once(' ')?;
            let (digest, rest) = rest.split_once(' ')?;
            Some((count, digest, rest.split_once(' ')?.1))
        };
        let (count, digest, objects) = whole().ok_or_else(|| Later(format!("source EXPORT: OBJS {diff}")))?;
        let line = format!(
            "MOVE STAGE {} {:016x} {} {} authority={:x} 1 {count} {digest} {objects}",
            m.slot, m.id, m.from, m.epoch, src.authority
        );
        let said = self.send(&dst, &line, "final copy");
        // "OK" or "NO" and the word after it.
        let end = said.bytes().skip(3).position(|c| c == b' ').map_or(said.len(), |at| at + 3);
        self.note(format_args!("final copy ({count} objects): {}", &said[..end]));
        if said.starts_with("NO E_VERSION_CONFLICT") {
            // Another driver's copy, which the next comparison settles; or the source lost what it had copied ahead.
            self.conflicts += 1;
            if self.conflicts < CONFLICTS {
                return Ok(Later("final stage: E_VERSION_CONFLICT (retrying)".into()));
            }
            let why = "the source's sealed image is older than the destination's copy";
            return Ok(self.give_up(version, p, m, why));
        }
        if !said.starts_with("OK") {
            let why = format!("destination STAGE final: {}", or_silence(&said));
            return Err(self.refused(version, p, m, why));
        }
        self.advance(version, p, m, "staged")
    }

    /// Whether nobody of the source serves the slot (docs/MIGRATION_FAIL_CLOSED.md 5b). Err: why not yet; true: one does.
    fn gate(&mut self, p: &Placement, m: &Move) -> Result<(), (String, bool)> {
        let mut primaries = 0;
        for (node, at) in Self::members(p, m.from) {
            let role = self.ask(at, "MOVE ROLE");
            if role.starts_with("ROLE m") {
                return Err((format!("commit gate: source node {node} is promoting"), false));
            }
            if !role.starts_with("ROLE p") {
                continue;
            }
            match self.report(at, m.slot) {
                None => return Err((format!("commit gate: no INFO from source node {node}"), false)),
                Some(r) if r.serving => {
                    let why = format!("commit gate: source node {node} serves the slot");
                    self.note(format_args!("{why}"));
                    return Err((why, true));
                }
                Some(_) => primaries += 1,
            }
        }
        if primaries == 0 { Err(("commit gate: no source primary answers".into(), false)) } else { Ok(()) }
    }

    /// The slot is the destination's from the move's epoch on.
    fn commit(&mut self, version: u64, p: &Placement, m: &Move) -> Step {
        if Some(m.epoch) != p.epoch.checked_add(1) {
            return Ok(Later(format!("move epoch {} is not placement epoch + 1", m.epoch)));
        }
        if let Err((why, serves)) = self.gate(p, m) {
            if serves {
                self.serving += 1;
                return Ok(if self.serving < SERVING { Later(why) } else { self.give_up(version, p, m, &why) });
            }
            if why != self.waited {
                self.note(format_args!("{why} (waiting)"));
                self.waited = why.clone();
            }
            return Ok(Later(why));
        }
        let mut next = p.clone();
        (next.epoch, next.slots[usize::from(m.slot)]) = (m.epoch, m.to as u8);
        next.under_way = Some(Move { state: "committed", ..m.clone() });
        next.v2 |= self.v2;
        if next.v2 {
            next.arrived[usize::from(m.slot)] = Arrival { by: m.id, epoch: m.epoch };
        }
        if self.change(version, &next, format_args!("commit move {:016x} at epoch {}", m.id, m.epoch)) == "OK" {
            self.stops("committed")?;
        }
        Ok(On)
    }

    fn activate(&mut self, version: u64, p: &Placement, m: &Move) -> Step {
        let dst = self.primary(p, m.to).map_err(Later)?;
        let said = self.ask(dst.at, &format!("MOVE ACTIVATE {}", m.slot));
        let without = Placement { under_way: None, ..p.clone() };
        if !said.starts_with("OK") {
            let why = format!("destination ACTIVATE: {}", or_silence(&said));
            if !said.contains("proof=missing") {
                return Ok(Later(why));
            }
            // Its primary lost the copy, and no driver can bring it back. Other moves must go on, and the source keeps its
            // seal: a repair needs that.
            let what = format!("clear committed move {:016x} (destination unproven)", m.id);
            if self.change(version, &without, format_args!("{what}")) != "OK" {
                return Ok(Later(why));
            }
            return Ok(Ends(format!(
                "STUCK the destination holds no evidence of move {:016x} (proof=missing): slot {} stays unavailable \
                 until repaired",
                m.id, m.slot
            )));
        }
        self.note(format_args!("activated at group {}", m.to));
        self.stops("activated")?;
        self.refresh(p);
        self.change(version, &without, format_args!("move {:016x} done", m.id));
        Ok(On)
    }

    /// A seal that came late, or whose driver died before it undid it, must not stay.
    fn settle_owner(&mut self, p: &Placement, slot: u16, end: Instant) {
        while Instant::now() < end {
            if let Ok(owner) = self.primary(p, p.slots[usize::from(slot)].into()) {
                let said = self.ask(owner.at, &format!("MOVE UNSEAL {slot}"));
                if said.starts_with("OK") {
                    return;
                }
                self.note(format_args!("unseal at the owner: {said}"));
            }
            pause();
        }
    }

    /// Which move gave each slot to its group, for those from before placement v2, where what the groups have on record
    /// leaves no doubt (docs/MIGRATION_FAIL_CLOSED.md 15). The others are named.
    pub fn backfill(&mut self) -> String {
        let end = Instant::now() + PATIENCE;
        let mut why = "deadline".to_string();
        while Instant::now() < end {
            let (version, p) = match sync(&self.from, ask_sync) {
                Ok(newest) => newest,
                Err(no) => {
                    why = no;
                    pause();
                    continue;
                }
            };
            if p.under_way.is_some() {
                return "NO a move is in progress".into();
            }
            let all: Result<Vec<_>, _> = (0..p.groups.len() as u16).map(|g| self.records(&p, g)).collect();
            let all = match all {
                Ok(all) => all,
                Err(no) => return format!("NO {no}"),
            };
            let (mut next, mut added, mut unresolved) = (p.clone(), 0, Vec::new());
            for slot in (0..SLOTS).filter(|&s| p.arrived[s].by == 0 && all.iter().any(|g| g.contains_key(&s))) {
                match came_by(&all, slot, p.slots[slot].into(), p.epoch) {
                    Ok(a) => {
                        next.arrived[slot] = a;
                        added += 1;
                    }
                    Err(no) => unresolved.push(format!("{slot}:{no}")),
                }
            }
            let tail = match unresolved.len() {
                0 => String::new(),
                n => format!("; UNRESOLVED {n} {}", unresolved.join(",")),
            };
            if added == 0 {
                return format!("NOTHING{tail}");
            }
            (next.v2, next.epoch) = (true, p.epoch + 1); // the nodes adopt it by its epoch
            let what = format!("backfill {added} arrivals at epoch {}", next.epoch);
            let said = self.change(version, &next, format_args!("{what}"));
            if said == "OK" {
                self.refresh(&next);
                return format!("BACKFILLED {added} at epoch {}{tail}", next.epoch);
            }
            why = format!("placement changed: {said}");
        }
        format!("STUCK {why}")
    }

    fn records(&mut self, p: &Placement, group: u16) -> Result<BTreeMap<usize, Record>, String> {
        let at = self.primary(p, group)?.at;
        let said = self.ask(at, "MOVE STATES");
        let mut words = said.strip_prefix("STATES ").unwrap_or_default().split_ascii_whitespace();
        let n: usize =
            words.next().and_then(|n| n.parse().ok()).ok_or_else(|| format!("group {group} STATES: {said}"))?;
        let one = |w: &str| {
            let [slot, phase, flags, by, epoch, durable] = w.split(':').collect::<Vec<_>>()[..] else { return None };
            let slot = slot.parse().ok().filter(|&s| s < SLOTS)?;
            let (phase, flags, epoch) = (phase.parse().ok()?, flags.parse().ok()?, epoch.parse().ok()?);
            let by = u64::from_str_radix(by, 16).ok()?;
            let durable = durable.parse::<i32>().ok()? != 0;
            Some((slot, Record { phase, flags, by, epoch, durable }))
        };
        let all: Option<_> = (0..n).map(|_| one(words.next()?)).collect();
        all.ok_or_else(|| format!("group {group} sent a malformed state"))
    }
}

/// The words after the first `n`.
fn skip(text: &str, n: usize) -> SplitAsciiWhitespace<'_> {
    let mut words = text.split_ascii_whitespace();
    words.by_ref().take(n).for_each(|_| {});
    words
}

fn came_by(all: &[BTreeMap<usize, Record>], slot: usize, owner: usize, epoch: u64) -> Result<Arrival, &'static str> {
    let Some(&own) = all[owner].get(&slot) else { return Err("owner-has-no-record") };
    match own {
        _ if own.phase != ACTIVE => return Err("owner-not-active"),
        _ if own.flags & 1 != 0 => return Err("owner-unsealed"),
        _ if own.by == 0 || own.epoch == 0 || own.epoch > epoch || !own.durable => return Err("owner-record-unusable"),
        _ => {}
    }
    let others = || all.iter().enumerate().filter(|(g, _)| *g != owner).filter_map(|(_, r)| r.get(&slot));
    if others().any(|o| o.by > own.by) {
        return Err("later-move-elsewhere");
    }
    // Only the seal of the group that it came from belongs to the same move.
    if others().any(|o| o.by == own.by && o.phase != SEALED) {
        return Err("ambiguous");
    }
    Ok(Arrival { by: own.by, epoch: own.epoch })
}

#[cfg(test)]
mod replies;
