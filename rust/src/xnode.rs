//! The protocol between the shards of different groups (docs/CROSS_NODE_EXCHANGE_DESIGN.md; src/core/node_link.cpp), as
//! a function: connections, frames and the time go in, and what to send, close and dial comes out. It has no sockets, so
//! a test can put them in any order.
//!
//! Each shard dials every shard of the other groups and sends its frames there; the other way goes one answer to the
//! Hello and nothing else. What a follow-up leaves at another shard is counted here until it ends. That a count is right
//! after any loss is the work of SYNC: it says what the other shard holds, and names the connection it knows that for.

use std::mem::take;

use crate::cluster::Map;
use crate::id::{ObjectId, le64};
use crate::replica::u32_at;
use crate::types::FollowUp;

pub const HELLO: usize = 48;
pub const ANSWER: usize = 32;
pub const FRAME: usize = 64;

const MAGIC_V1: &[u8; 4] = b"SNCL";
/// C++ writes its "SNC2" as a number, and that one has two letters the other way round.
const MAGIC: &[u8; 4] = b"SCN2";
const MAGIC_ANSWER: &[u8; 4] = b"SNCA";
const VERSION: u32 = 2;
const MS: u64 = 1_000_000;
const RETRY: u64 = 100 * MS;
/// Of bytes waiting for a socket: beyond it a link takes no more.
const ROOM: usize = 1 << 20;

const DATA: u8 = 0;
const END: u8 = 1;
const SYNC: u8 = 2;
const HEARTBEAT: u8 = 3;

/// Who counts a follow-up on its way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Counted {
    No,
    /// Its sender, from now until it ends here.
    There,
    /// Its receiver did, until now: an exchange of its own comes back.
    Here,
}

/// A follow-up between groups.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Data {
    pub source: ObjectId,
    pub target: ObjectId,
    pub what: FollowUp,
    /// The low half of the sender's placement epoch.
    pub epoch: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Frame {
    Data(Data, Counted),
    /// `n` of the follow-ups that instance `to` counts here have ended.
    End {
        n: u64,
        to: u64,
    },
    /// What the sender holds of instance `to`, having received so many counted frames on that connection of it.
    Sync {
        conn: u64,
        seq: u32,
        received: u64,
        held: u64,
        to: u64,
    },
    /// `conn`: the connection that the sender has from the receiver; 0: none.
    Heartbeat {
        conn: u64,
        received: u64,
        paused: bool,
        blocked: bool,
    },
    Unknown,
}

fn words(w: [u64; 4], op: u32, fail_op: u32, [len, kind, flags]: [u8; 3], epoch: u32, args: [u64; 2]) -> [u8; FRAME] {
    let mut f = [0; FRAME];
    for (i, w) in w.iter().enumerate() {
        f[8 * i..8 * i + 8].copy_from_slice(&w.to_le_bytes());
    }
    f[32..36].copy_from_slice(&op.to_le_bytes());
    f[36..40].copy_from_slice(&fail_op.to_le_bytes());
    (f[40], f[41], f[42]) = (len, kind, flags);
    f[44..48].copy_from_slice(&epoch.to_le_bytes());
    f[48..56].copy_from_slice(&args[0].to_le_bytes());
    f[56..].copy_from_slice(&args[1].to_le_bytes());
    f
}

impl Frame {
    fn encode(&self) -> [u8; FRAME] {
        let control = |w, op, kind| words(w, op, 0, [0, kind, 0], 0, [0; 2]);
        match *self {
            Frame::Data(d, counted) => {
                let flags = match counted {
                    Counted::No => 0,
                    Counted::There => 1,
                    Counted::Here => 2,
                };
                let w = [d.source.hi, d.source.lo, d.target.hi, d.target.lo];
                words(w, d.what.op, d.what.fail_op, [d.what.len, DATA, flags], d.epoch, d.what.args)
            }
            Frame::End { n, to } => control([n, 0, 0, to], 0, END),
            Frame::Sync { conn, seq, received, held, to } => control([conn, received, held, to], seq, SYNC),
            Frame::Heartbeat { conn, received, paused, blocked } => {
                control([conn, received, 0, 0], u32::from(paused) | u32::from(blocked) << 1, HEARTBEAT)
            }
            Frame::Unknown => unreachable!("never sent"),
        }
    }

    fn decode(f: &[u8; FRAME]) -> Frame {
        let w = |i: usize| le64(&f[8 * i..]);
        let op = u32_at(f, 32);
        match f[41] {
            DATA => {
                // Of arguments that are not all there the rest is 0.
                let mut args = [0; 16];
                let n = usize::from(f[40]).min(16);
                args[..n].copy_from_slice(&f[48..48 + n]);
                let args = [le64(&args), le64(&args[8..])];
                let what = FollowUp { op, fail_op: u32_at(f, 36), len: n as u8, args };
                let (source, target) = (ObjectId { hi: w(0), lo: w(1) }, ObjectId { hi: w(2), lo: w(3) });
                let counted = match f[42] {
                    c if c & 2 != 0 => Counted::Here,
                    c if c & 1 != 0 => Counted::There,
                    _ => Counted::No,
                };
                Frame::Data(Data { source, target, what, epoch: u32_at(f, 44) }, counted)
            }
            END => Frame::End { n: w(0), to: w(3) },
            SYNC => Frame::Sync { conn: w(0), received: w(1), held: w(2), to: w(3), seq: op },
            HEARTBEAT => Frame::Heartbeat { conn: w(0), received: w(1), paused: op & 1 != 0, blocked: op & 2 != 0 },
            _ => Frame::Unknown,
        }
    }
}

/// A member of a shard's group, and its run.
type Who = (u16, u64);

/// This shard's links, as one run of them names itself.
#[derive(Clone, Copy, Debug)]
pub struct Me {
    pub group: u16,
    pub shard: u16,
    pub member: u16,
    /// Higher than that of any run before.
    pub incarnation: u64,
    /// Off on every node at once: nothing is counted.
    pub accounting: bool,
    pub times: Times,
}

/// In nanoseconds.
#[derive(Clone, Copy, Debug)]
pub struct Times {
    /// An idle link says something this often.
    pub beat: u64,
    /// So long without a word, and a connection is dead.
    pub dead: u64,
    /// So long out of reach, and what is counted at a member no longer holds back new work here.
    pub release: u64,
}

/// Whose count a follow-up is in: a run of a member, as long as its entry has that serial number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tag {
    pub link: u32,
    pub member: u16,
    pub(crate) serial: u32,
}

/// What the links want done. In this order, and before anything else goes in.
#[derive(Debug, PartialEq, Eq)]
pub enum Do {
    /// Connect to that member of that link's group.
    Dial {
        link: u32,
        member: u16,
    },
    /// Close the connection this shard made; `reset`: with what it has not sent.
    Hang {
        link: u32,
        reset: bool,
    },
    /// Close one it took.
    Close {
        conn: usize,
        reset: bool,
    },
    Answer {
        conn: usize,
        answer: [u8; ANSWER],
    },
    /// Forget every follow-up with that tag: who counted it is gone.
    Purge(Tag),
}

crate::gauges! {
    /// Of all runs. `end_underflow`, `held_underflow` and `debt_increases` stay 0.
    Counters "xnode_": bindings identified bind_mismatch syncs_sent syncs_exact syncs_stale sync_correction sync_r_anomalies
    ends_sent end_items_sent ends_received end_items_received replies_pushed replies_returned dispositions stale_tags
    end_underflow held_underflow debt_increases quarantines q_in_down q_blocked q_not_bound quarantine_out_resets
    retirements reply_drops ignored_frames heartbeats_sent silence_closes out_resets steers fenced m_conflicts
}

crate::gauges! {
    Refusals "link_": version_refusals accounting_refusals
}

crate::gauges! {
    /// How it stands now.
    Now "xnode_": remote_live debt held_for_peers end_owed links_unbound links_bound entries entries_quarantined
    entry_slots
}

pub struct Links {
    me: Me,
    shape: u32,
    epoch: u64,
    /// Of each group.
    shards: Vec<u16>,
    /// Of each group: its first link. Its own has none.
    first: Vec<u32>,
    links: Vec<Link>,
    taken: Vec<Option<In>>,
    /// The port is open. Before that nothing is dialed, so two runs of one member never both have connections.
    listening: bool,
    paused: bool,
    blocked: bool,
    /// What was sent before may be lost.
    resume: bool,
    /// What is counted at others and not quarantined.
    live: u64,
    checked: u64,
    todo: Vec<Do>,
    counters: Counters,
    refusals: Refusals,
}

/// To one shard of another group.
struct Link {
    members: Vec<Entry>,
    /// The member dialed now or next.
    at: u16,
    seq: u32,
    state: State,
}

enum State {
    /// Until then.
    Down(u64),
    Dialing,
    Up(Box<Out>),
}

/// A connection this shard made.
struct Out {
    conn: u64,
    seq: u32,
    unsent: Vec<u8>,
    off: usize,
    answer: Vec<u8>,
    /// Who took it, by the answer and by the SYNC that names it. Counted frames go only once both say the same.
    answered: Option<Who>,
    synced: Option<Who>,
    bound: bool,
    /// Counted frames.
    pushed: u64,
    pushed_at: u64,
    /// Whether the last heartbeat on it said blocked.
    said_blocked: Option<bool>,
    /// By the heartbeats of who took it: the last one, and since when they name another connection, or show that nothing
    /// more arrives on this one.
    heard_at: u64,
    other_since: u64,
    stuck_since: u64,
    received: u64,
    /// Since when only another member has a connection to here.
    steer_since: u64,
}

/// One it took.
struct In {
    heard_at: u64,
    from: Option<Hello>,
    /// Counted frames.
    received: u64,
    ended: bool,
}

#[derive(Clone, Copy)]
struct Hello {
    tag: Tag,
    incarnation: u64,
    conn: u64,
    seq: u32,
}

impl Hello {
    fn who(&self) -> Who {
        (self.tag.member, self.incarnation)
    }
}

/// What is known of one member of a link's group: of its current run, as of none when that is 0.
#[derive(Clone, Copy, Default)]
struct Entry {
    /// The highest seen, also by earlier runs of this shard's links. A lower one is refused.
    highest: u64,
    incarnation: u64,
    serial: u32,
    /// What this shard has there.
    count: u64,
    /// Then `count` is a debt that holds nothing back.
    quarantined: bool,
    /// What it has here, and what of that ended without an answer and was not yet said.
    held: u64,
    owed: u64,
    sync_owed: bool,
    connected_at: u64,
    bound_at: u64,
    blocked_since: u64,
    paused: bool,
}

/// For `now - since`, where 0 is never.
fn held_for(since: u64, now: u64, long: u64) -> bool {
    since != 0 && now.saturating_sub(since) >= long
}

impl Links {
    /// `before`: the links of an earlier run of this shard in this process.
    pub fn new(map: &Map, me: Me, before: Option<&Links>) -> Links {
        let (mut first, mut links) = (Vec::new(), Vec::new());
        for (g, of) in (0..).zip(&map.groups) {
            first.push(links.len() as u32);
            for _ in 0..if g == me.group { 0 } else { of.shards } {
                let members = vec![Entry::default(); of.members.len()];
                links.push(Link { members, at: 0, seq: 0, state: State::Down(0) });
            }
        }
        if let Some(b) = before {
            let known = b.links.iter().flat_map(|l| &l.members).map(|e| e.highest);
            links.iter_mut().flat_map(|l: &mut Link| &mut l.members).zip(known).for_each(|(e, h)| e.highest = h);
        }
        Links {
            me,
            shape: map.shape_crc(),
            epoch: map.epoch,
            shards: map.groups.iter().map(|g| g.shards).collect(),
            first,
            links,
            taken: Vec::new(),
            listening: false,
            paused: false,
            blocked: false,
            resume: false,
            live: 0,
            checked: 0,
            todo: Vec::new(),
            counters: before.map_or(Counters::default(), |b| b.counters),
            refusals: before.map_or(Refusals::default(), |b| b.refusals),
        }
    }

    pub fn count(&self) -> u32 {
        self.links.len() as u32
    }

    pub fn link(&self, group: u16, shard: u16) -> u32 {
        self.first[usize::from(group)] + u32::from(shard)
    }

    /// The group at its other end, and the shard.
    pub fn peer(&self, link: u32) -> (u16, u16) {
        // This group's first is that of the next one.
        let g = self.first.partition_point(|&f| f <= link) - 1;
        (g as u16, (link - self.first[g]) as u16)
    }

    pub fn incarnation(&self) -> u64 {
        self.me.incarnation
    }

    pub fn counters(&self) -> (Counters, Refusals) {
        (self.counters, self.refusals)
    }

    /// The highest run seen of any member.
    pub fn highest(&self) -> u64 {
        self.links.iter().flat_map(|l| &l.members).map(|e| e.highest).max().unwrap_or(0)
    }

    pub fn now(&self) -> Now {
        let all = self.links.iter().flat_map(|l| &l.members);
        let bound = (0..self.count()).filter(|&l| self.ready(l)).count() as u64;
        let mut n = Now { remote_live: self.live, links_bound: bound, ..Now::default() };
        n.links_unbound = u64::from(self.count()) - bound;
        for e in all {
            n.entry_slots += 1;
            if e.incarnation != 0 {
                n.entries += 1;
                n.entries_quarantined += u64::from(e.quarantined);
                n.debt += if e.quarantined { e.count } else { 0 };
                n.held_for_peers += e.held;
                n.end_owed += e.owed;
            }
        }
        n
    }

    pub fn accounting(&self) -> bool {
        self.me.accounting
    }

    /// What is counted at others and holds back new work here.
    pub fn live(&self) -> u64 {
        self.live
    }

    /// What to do now.
    pub fn todo(&mut self) -> Vec<Do> {
        take(&mut self.todo)
    }

    /// Whether something was lost that only asking every object again brings back, since the last call.
    pub fn resume(&mut self) -> bool {
        take(&mut self.resume)
    }

    pub fn set_epoch(&mut self, epoch: u64) {
        self.epoch = epoch;
    }

    pub fn listens(&mut self) {
        self.listening = true;
    }

    /// Nothing is read from the connections this shard took.
    pub fn pause(&mut self, on: bool) {
        self.paused = on;
    }

    fn entry(&mut self, link: u32, member: u16) -> &mut Entry {
        &mut self.links[link as usize].members[usize::from(member)]
    }

    fn out(&self, link: u32) -> Option<&Out> {
        if let State::Up(o) = &self.links[link as usize].state { Some(o) } else { None }
    }

    fn out_mut(&mut self, link: u32) -> Option<&mut Out> {
        if let State::Up(o) = &mut self.links[link as usize].state { Some(o) } else { None }
    }

    /// The connection that this run of a member has to here.
    fn from(&self, link: u32, who: Who) -> Option<(&In, &Hello)> {
        let all = self.taken.iter().flatten().filter_map(|i| Some((i, i.from.as_ref()?)));
        all.into_iter().find(|(_, h)| h.tag.link == link && h.who() == who)
    }

    /// Counted follow-ups may go there.
    pub fn ready(&self, link: u32) -> bool {
        self.out(link).is_some_and(|o| o.bound || !self.me.accounting)
    }

    pub fn room(&self, link: u32) -> bool {
        self.out(link).is_some_and(|o| o.unsent.len() - o.off < ROOM)
    }

    pub fn unsent(&self, link: u32) -> &[u8] {
        self.out(link).map_or(&[], |o| &o.unsent[o.off..])
    }

    pub fn sent(&mut self, link: u32, n: usize) {
        let Some(o) = self.out_mut(link) else { return };
        o.off += n;
        if o.off == o.unsent.len() || o.off >= ROOM {
            o.unsent.drain(..o.off);
            o.off = 0;
        }
    }

    fn push(&mut self, link: u32, f: Frame, now: u64) {
        let o = self.out_mut(link).expect("it is up");
        o.unsent.extend(f.encode());
        o.pushed_at = now;
    }

    fn set_count(&mut self, link: u32, member: u16, n: u64) {
        let e = self.entry(link, member);
        let was = e.count;
        e.count = n;
        if !e.quarantined {
            self.live = self.live - was + n;
        } else if n > was {
            self.counters.debt_increases += 1;
            eprintln!("snc: node link: quarantined count raised from {was} to {n}");
        }
    }

    /// The beginning of an exchange of this shard. The link is ready.
    pub fn push_counted(&mut self, link: u32, d: Data, now: u64) {
        let o = self.out_mut(link).expect("it is ready");
        if let Some((member, _)) = o.answered.filter(|_| o.bound) {
            o.pushed += 1;
            let n = self.entry(link, member).count + 1;
            self.set_count(link, member, n);
        }
        let counted = if self.me.accounting { Counted::There } else { Counted::No };
        self.push(link, Frame::Data(d, counted), now);
    }

    fn release(&mut self, t: Tag) -> Option<&mut Entry> {
        let e = &mut self.links[t.link as usize].members[usize::from(t.member)];
        if e.serial != t.serial {
            return None;
        }
        if e.held == 0 {
            self.counters.held_underflow += 1;
            underflow("held_for", t, 0, 1);
        }
        e.held = e.held.saturating_sub(1);
        Some(e)
    }

    /// What came with that tag ended here, and no answer to it goes back. Whoever counts it is told.
    pub fn dispose(&mut self, t: Tag) {
        let Some(e) = self.release(t) else { return self.counters.stale_tags += 1 };
        e.owed += 1;
        self.counters.dispositions += 1;
    }

    /// The answer to what came with that tag. False: it cannot go now, and what it answers is to be disposed of.
    pub fn push_reply(&mut self, t: Tag, d: Data, now: u64) -> bool {
        let to = self.out(t.link).filter(|o| o.bound).and_then(|o| o.answered);
        if to.is_none_or(|(member, _)| member != t.member) || self.release(t).is_none() {
            return false;
        }
        self.counters.replies_pushed += 1;
        self.push(t.link, Frame::Data(d, Counted::Here), now);
        true
    }

    /// An exchange of this shard came back with that tag. False: nothing here counts it, so it is none.
    fn take_reply(&mut self, t: Tag) -> bool {
        let e = *self.entry(t.link, t.member);
        if e.serial != t.serial {
            self.counters.stale_tags += 1;
            return false;
        }
        if e.count == 0 {
            self.counters.end_underflow += 1;
            underflow("count (counted reply)", t, 0, 1);
            return false;
        }
        self.set_count(t.link, t.member, e.count - 1);
        self.counters.replies_returned += 1;
        true
    }

    /// What is owed to who can hear it now. After all that arrived.
    pub fn settle(&mut self, now: u64) {
        if !self.me.accounting {
            return;
        }
        for l in 0..self.count() {
            let Some((o, who)) = self.out(l).and_then(|o| Some((o, o.answered?))) else { continue };
            let bound = o.bound;
            let e = *self.entry(l, who.0);
            if bound && e.owed != 0 && self.room(l) {
                self.entry(l, who.0).owed = 0;
                self.counters.ends_sent += 1;
                self.counters.end_items_sent += e.owed;
                self.push(l, Frame::End { n: e.owed, to: who.1 }, now);
            }
            if !e.sync_owed || !self.room(l) {
                continue;
            }
            // Behind everything already on its way, whose effect `held` shows. It says what an END would.
            let Some((i, h)) = self.from(l, who) else { continue };
            let sync = Frame::Sync { conn: h.conn, seq: h.seq, received: i.received, held: e.held, to: who.1 };
            let e = self.entry(l, who.0);
            (e.owed, e.sync_owed) = (0, false);
            self.counters.syncs_sent += 1;
            self.push(l, sync, now);
        }
    }

    /// The dialed connection is there; `conn`: a number nobody can guess.
    pub fn connected(&mut self, link: u32, conn: u64, now: u64) {
        let me = self.me;
        let l = &mut self.links[link as usize];
        l.seq += 1;
        let hello = [
            &MAGIC[..],
            &me.group.to_le_bytes(),
            &me.shard.to_le_bytes(),
            &self.shape.to_le_bytes(),
            &VERSION.to_le_bytes(),
            &self.epoch.to_le_bytes(),
            &conn.to_le_bytes(),
            &me.incarnation.to_le_bytes(),
            &me.member.to_le_bytes(),
            &[u8::from(me.accounting), 0],
            &l.seq.to_le_bytes(),
        ];
        l.state = State::Up(Box::new(Out {
            conn,
            seq: l.seq,
            unsent: hello.concat(),
            off: 0,
            answer: Vec::new(),
            answered: None,
            synced: None,
            bound: false,
            pushed: 0,
            pushed_at: now,
            said_blocked: None,
            heard_at: 0,
            other_since: 0,
            stuck_since: 0,
            received: 0,
            steer_since: 0,
        }));
        self.resume |= !me.accounting;
    }

    /// The dial failed, or the connection ended. The group's next member is tried, as its primary may have changed.
    pub fn disconnected(&mut self, link: u32, now: u64) {
        let l = &mut self.links[link as usize];
        l.at = (l.at + 1) % l.members.len() as u16;
        l.state = State::Down(now + RETRY);
    }

    fn hang(&mut self, link: u32, reset: bool, now: u64) {
        self.todo.push(Do::Hang { link, reset });
        self.disconnected(link, now);
    }

    /// Of the connection this shard made: the other end answers the Hello once and says nothing more.
    pub fn answered(&mut self, link: u32, bytes: &[u8], now: u64) {
        let Some(o) = self.out_mut(link) else { return };
        if o.answered.is_some() || o.answer.len() + bytes.len() > ANSWER {
            eprintln!("snc: node link: bytes after the HelloAck on link {link}, closing");
            return self.hang(link, false, now);
        }
        o.answer.extend(bytes);
        if o.answer.len() < ANSWER {
            return;
        }
        let a = &o.answer;
        let who = (u32_at(a, 24) as u16, le64(&a[16..]));
        if a[..4] != *MAGIC_ANSWER || le64(&a[8..]) != o.conn {
            eprintln!("snc: node link: a bad HelloAck on link {link}, closing");
            return self.hang(link, false, now);
        }
        if usize::from(who.0) >= self.links[link as usize].members.len() || !self.admit(link, who, now, None) {
            return self.hang(link, true, now);
        }
        let Some(o) = self.out_mut(link) else { return };
        o.answered = Some(who);
        let other = o.synced.is_some_and(|s| s != who);
        self.counters.identified += 1;
        if other {
            self.counters.bind_mismatch += 1;
            eprintln!("snc: node link: link {link}: HelloAck and binding SYNC name different instances, resetting");
            return self.hang(link, true, now);
        }
        if self.from(link, who).is_some() {
            self.entry(link, who.0).sync_owed = true;
        }
        self.bind(link);
    }

    /// Whether that run of a member may speak: never one older than any seen, and a new one only once the older is gone,
    /// with all its connections. `but`: the connection that asks.
    fn admit(&mut self, link: u32, (member, run): Who, now: u64, but: Option<usize>) -> bool {
        let dead = self.me.times.dead;
        let e = self.entry(link, member);
        let highest = e.highest;
        if run < highest {
            self.counters.m_conflicts += 1;
            eprintln!(
                "snc: node link: refused link {link} member {member} incarnation {run}: below the highest seen \
                 ({highest}): a retired instance, or a restored data directory (raise it with --links-generation-min)"
            );
            return false;
        }
        if run == highest {
            // Known to an earlier run of this shard's links: the entry may still be empty.
            if e.incarnation == 0 {
                (e.incarnation, e.connected_at, e.bound_at) = (run, now, now);
            }
            return true;
        }
        let older = |(i, c): (usize, &Option<In>)| {
            let c = c.as_ref().filter(|_| Some(i) != but)?;
            let h = c.from.filter(|h| h.tag.link == link && h.tag.member == member && h.incarnation < run)?;
            Some((i, h.incarnation, c.heard_at))
        };
        let older: Vec<_> = self.taken.iter().enumerate().filter_map(older).collect();
        if let Some((_, live, _)) = older.iter().find(|o| now.saturating_sub(o.2) < dead) {
            self.counters.m_conflicts += 1;
            eprintln!(
                "snc: node link: refused link {link} member {member} incarnation {run} while incarnation {live} is live \
                 (two instances of one member?)"
            );
            return false;
        }
        for (conn, ..) in older {
            self.close(conn, true);
            self.counters.fenced += 1;
        }
        if self.out(link).and_then(|o| o.answered).is_some_and(|(m, r)| m == member && r < run) {
            self.hang(link, true, now);
            self.counters.fenced += 1;
        }
        if highest != 0 {
            self.counters.retirements += 1;
            self.set_count(link, member, 0);
        }
        let e = self.entry(link, member);
        let serial = e.serial;
        *e = Entry { highest: run, incarnation: run, connected_at: now, bound_at: now, ..Entry::default() };
        e.serial = serial + u32::from(highest != 0);
        if highest != 0 {
            self.todo.push(Do::Purge(Tag { link, member, serial }));
        }
        true
    }

    fn bind(&mut self, link: u32) {
        let accounting = self.me.accounting;
        let Some(o) = self.out_mut(link) else { return };
        let Some((member, _)) = o.answered.filter(|_| accounting && !o.bound && o.synced == o.answered) else { return };
        let e = &mut self.links[link as usize].members[usize::from(member)];
        if e.blocked_since != 0 {
            return;
        }
        if e.quarantined {
            e.quarantined = false;
            self.live += e.count;
        }
        self.out_mut(link).expect("it is up").bound = true;
        self.counters.bindings += 1;
        self.resume = true;
    }

    /// A connection arrived at the port. Its number, which is free again once it is closed.
    pub fn accepted(&mut self, now: u64) -> usize {
        assert!(self.todo.is_empty(), "a number may be in there");
        let new = Some(In { heard_at: now, from: None, received: 0, ended: false });
        match self.taken.iter().position(Option::is_none) {
            Some(i) => {
                self.taken[i] = new;
                i
            }
            None => {
                self.taken.push(new);
                self.taken.len() - 1
            }
        }
    }

    /// Bytes came on it.
    pub fn heard(&mut self, conn: usize, now: u64) {
        self.taken[conn].iter_mut().for_each(|c| c.heard_at = now);
    }

    /// It ended.
    pub fn closed(&mut self, conn: usize) {
        self.taken[conn] = None;
    }

    fn close(&mut self, conn: usize, reset: bool) {
        self.todo.push(Do::Close { conn, reset });
        self.closed(conn);
    }

    /// The first bytes of a connection, as far as they are here. True: enough, and the connection is taken or closed.
    pub fn hello(&mut self, conn: usize, b: &[u8], now: u64) -> bool {
        if b.starts_with(MAGIC_V1) {
            eprintln!("snc: node link: refused a peer: wire v1, this node speaks v2 (upgrade every node)");
            self.refusals.version_refusals += 1;
            self.close(conn, false);
            return true;
        }
        let Some(h) = b.first_chunk::<HELLO>() else { return false };
        match self.greeted(conn, h, now) {
            None => self.close(conn, false),
            Some(answer) => self.todo.push(Do::Answer { conn, answer }),
        }
        true
    }

    fn greeted(&mut self, conn: usize, h: &[u8; HELLO], now: u64) -> Option<[u8; ANSWER]> {
        let u16_at = |at: usize| u16::from_le_bytes([h[at], h[at + 1]]);
        let (group, shard, crc, version) = (u16_at(4), u16_at(6), u32_at(h, 8), u32_at(h, 12));
        let (nonce, run, member, seq) = (le64(&h[24..]), le64(&h[32..]), u16_at(40), u32_at(h, 44));
        let there = group != self.me.group && self.shards.get(usize::from(group)).is_some_and(|n| shard < *n);
        let members = |l: u32| self.links[l as usize].members.len();
        let why = match () {
            _ if h[..4] != *MAGIC => "not a node link",
            _ if version != VERSION => "another wire version",
            _ if crc != self.shape => "another cluster",
            _ if !there => "no such peer",
            _ if usize::from(member) >= members(self.link(group, shard)) => "no such member",
            _ => "",
        };
        if !why.is_empty() {
            eprintln!(
                "snc: node link: refused group {group} shard {shard}: {why} (its cluster shape crc {crc:08x}, ours {:08x})",
                self.shape
            );
            self.refusals.version_refusals += u64::from(why == "another wire version");
            return None;
        }
        let (its, ours) = (h[42] & 1 != 0, self.me.accounting);
        if its != ours {
            let on = |yes| if yes { "on" } else { "off" };
            eprintln!(
                "snc: node link: refused group {group} shard {shard} member {member}: cross-node accounting {} there, {} \
                 here (SNC_XNODE_ACCOUNTING must match on every node)",
                on(its),
                on(ours)
            );
            self.refusals.accounting_refusals += 1;
            return None;
        }
        let link = self.link(group, shard);
        if !self.admit(link, (member, run), now, Some(conn)) {
            return None;
        }
        // An older connection of the same member goes with what it has not delivered: what a member sends must arrive in the
        // order it sent it, or a credit could come after the word that it may be forgotten (docs/TRANSFERS.md).
        let same = |c: &Option<In>| {
            c.as_ref().and_then(|c| c.from).is_some_and(|h| (h.tag.link, h.tag.member) == (link, member))
        };
        let same: Vec<_> = (0..self.taken.len()).filter(|&i| same(&self.taken[i])).collect();
        same.into_iter().for_each(|i| self.close(i, false));
        let e = self.entry(link, member);
        e.sync_owed = true;
        let tag = Tag { link, member, serial: e.serial };
        self.taken[conn].as_mut().expect("open").from = Some(Hello { tag, incarnation: run, conn: nonce, seq });
        self.resume = true;
        let (me, zero) = (self.me, [0; 6]);
        let answer = [
            &MAGIC_ANSWER[..],
            &[0; 4],
            &nonce.to_le_bytes(),
            &me.incarnation.to_le_bytes(),
            &me.member.to_le_bytes(),
            &zero,
        ];
        Some(answer.concat().try_into().expect("32 bytes"))
    }

    /// The connection was not closed since it was `accepted`.
    pub fn open(&self, conn: usize) -> bool {
        self.taken[conn].is_some()
    }

    /// A frame on a connection whose Hello was taken. What the shard is to do with it, if that is its work. What comes
    /// back is counted out here, before the word about the count that may follow it.
    pub fn frame(&mut self, conn: usize, f: &[u8; FRAME], now: u64) -> Option<(Tag, Data, Counted)> {
        let c = self.taken[conn].as_mut()?;
        let h = c.from.expect("its Hello came first");
        let accounting = self.me.accounting;
        match Frame::decode(f) {
            Frame::Data(d, _) if !accounting => return Some((h.tag, d, Counted::No)),
            Frame::Data(d, counted) => {
                if f[42] & 1 != 0 {
                    c.received += 1;
                    self.entry(h.tag.link, h.tag.member).held += 1;
                }
                if counted == Counted::Here && !self.take_reply(h.tag) {
                    self.counters.reply_drops += 1;
                    return None;
                }
                return Some((h.tag, d, counted));
            }
            Frame::Heartbeat { conn, received, paused, blocked } => {
                self.beat(&h, conn, received, paused, blocked, now);
            }
            Frame::End { .. } | Frame::Sync { .. } if !accounting => {}
            Frame::End { n, to } if n != 0 && to == self.me.incarnation => {
                // Until it was bound the other shard could not answer what it was asked: it is asked again.
                self.resume |= !c.ended;
                c.ended = true;
                self.end(h.tag, n);
            }
            Frame::Sync { conn, seq, received, held, to } if to == self.me.incarnation => {
                self.sync(&h, conn, seq, received, held);
            }
            _ => self.counters.ignored_frames += 1,
        }
        None
    }

    fn end(&mut self, t: Tag, n: u64) {
        let count = self.entry(t.link, t.member).count;
        self.counters.ends_received += 1;
        self.counters.end_items_received += n;
        if n > count {
            self.counters.end_underflow += 1;
            underflow("count (END)", t, count, n);
        }
        self.set_count(t.link, t.member, count.saturating_sub(n));
    }

    /// It counts only for the connection there is now, and from who took that.
    fn sync(&mut self, h: &Hello, conn: u64, seq: u32, received: u64, held: u64) {
        let (link, who) = (h.tag.link, h.who());
        let named = self.out_mut(link).filter(|o| (o.conn, o.seq) == (conn, seq));
        let Some(o) = named.filter(|o| o.answered.or(o.synced).is_none_or(|w| w == who)) else {
            self.counters.syncs_stale += 1;
            return;
        };
        o.synced = Some(who);
        let pushed = o.pushed;
        self.counters.sync_r_anomalies += u64::from(received > pushed);
        let (was, n) = (self.entry(link, who.0).count, held + pushed.saturating_sub(received));
        self.set_count(link, who.0, n);
        self.counters.sync_correction += was.abs_diff(n);
        self.counters.syncs_exact += 1;
        self.resume = true;
        self.bind(link);
    }

    fn beat(&mut self, h: &Hello, conn: u64, received: u64, paused: bool, blocked: bool, now: u64) {
        let (link, who, dead) = (h.tag.link, h.who(), self.me.times.dead);
        let e = self.entry(link, who.0);
        e.paused = paused;
        if blocked {
            if e.blocked_since == 0 {
                e.blocked_since = now;
            }
        } else if take(&mut e.blocked_since) != 0 {
            self.bind(link);
        }
        let Some(o) = self.out_mut(link).filter(|o| o.answered == Some(who)) else { return };
        // After a gap nothing shows that it was so all the time.
        if held_for(o.heard_at, now, dead + 1) {
            (o.other_since, o.stuck_since) = (0, 0);
        }
        o.heard_at = now;
        if conn != o.conn {
            if o.other_since == 0 {
                o.other_since = now;
            }
            return;
        }
        o.other_since = 0;
        if received != o.received || paused || o.pushed <= received {
            (o.received, o.stuck_since) = (received, 0);
        } else if o.stuck_since == 0 {
            o.stuck_since = now;
        }
    }

    /// This primary waits for a standby that is not there: others are not to count on it.
    pub fn block(&mut self, on: bool, now: u64) {
        if self.blocked != on {
            self.blocked = on;
            (0..self.count()).for_each(|l| self.say(l, now));
        }
    }

    fn say(&mut self, link: u32, now: u64) {
        let Some(o) = self.out(link).filter(|_| self.room(link)) else { return };
        let seen = o.answered.and_then(|who| self.from(link, who));
        let (conn, received) = seen.map_or((0, 0), |(i, h)| (h.conn, i.received));
        self.push(link, Frame::Heartbeat { conn, received, paused: self.paused, blocked: self.blocked }, now);
        let blocked = self.blocked;
        self.out_mut(link).expect("it is up").said_blocked = Some(blocked);
        self.counters.heartbeats_sent += 1;
    }

    /// When `tick` has something to do.
    pub fn due(&self) -> u64 {
        let retry = |l: &Link| if let State::Down(t) = l.state { t } else { u64::MAX };
        let dials = self.links.iter().map(retry).filter(|_| self.listening).min().unwrap_or(u64::MAX);
        dials.min(self.checked + self.me.times.beat / 4)
    }

    /// Time passed. `unread`: whether bytes are waiting on that connection, or frames that were not taken.
    pub fn tick(&mut self, now: u64, unread: impl Fn(usize) -> bool) {
        if now - self.checked >= self.me.times.beat / 4 {
            self.checked = now;
            self.check(now, unread);
        }
        for (link, l) in (0..).zip(&mut self.links).filter(|_| self.listening) {
            if matches!(l.state, State::Down(t) if now >= t) {
                l.state = State::Dialing;
                self.todo.push(Do::Dial { link, member: l.at });
            }
        }
    }

    fn check(&mut self, now: u64, unread: impl Fn(usize) -> bool) {
        let Times { beat, dead, .. } = self.me.times;
        for l in 0..self.count() {
            let quiet = |o: &Out| now - o.pushed_at >= beat || o.said_blocked != Some(self.blocked);
            if self.out(l).is_some_and(quiet) {
                self.say(l, now);
            }
        }
        // Silence is death only where somebody listens.
        for i in 0..self.taken.len() {
            let silent = self.taken[i].as_ref().is_some_and(|c| now.saturating_sub(c.heard_at) >= dead);
            if silent && !self.paused && !unread(i) {
                self.close(i, true);
                self.counters.silence_closes += 1;
            }
        }
        for l in 0..self.count() {
            let Some(o) = self.out(l) else { continue };
            if held_for(o.other_since, o.heard_at, dead) || held_for(o.stuck_since, o.heard_at, dead) {
                self.hang(l, true, now);
                self.counters.out_resets += 1;
                continue;
            }
            let at = self.links[l as usize].at;
            let live = self.taken.iter().flatten().filter(|c| now.saturating_sub(c.heard_at) < dead);
            let members: Vec<u16> =
                live.filter_map(|c| c.from).filter(|h| h.tag.link == l).map(|h| h.tag.member).collect();
            let other = members.last().copied().filter(|_| !members.contains(&at));
            let o = self.out_mut(l).expect("it is up");
            match other {
                None => o.steer_since = 0,
                Some(_) if o.steer_since == 0 => o.steer_since = now,
                Some(m) if now - o.steer_since >= dead => {
                    self.hang(l, true, now);
                    let l = &mut self.links[l as usize];
                    (l.at, l.state) = (m, State::Down(now));
                    self.counters.steers += 1;
                }
                Some(_) => {}
            }
        }
        if self.me.accounting {
            self.quarantine(now);
        }
    }

    /// What is counted at a member out of reach must not hold back work here for ever.
    fn quarantine(&mut self, now: u64) {
        for h in self.taken.iter().flatten().filter_map(|c| c.from) {
            self.links[h.tag.link as usize].members[usize::from(h.tag.member)].connected_at = now;
        }
        for l in 0..self.count() {
            if let Some((member, _)) = self.out(l).filter(|o| o.bound).and_then(|o| o.answered) {
                self.entry(l, member).bound_at = now;
            }
            for m in 0..self.links[l as usize].members.len() as u16 {
                let (release, e) = (self.me.times.release, *self.entry(l, m));
                if e.incarnation == 0 || e.quarantined {
                    continue;
                }
                let why = if now - e.connected_at >= release {
                    self.counters.q_in_down += 1;
                    "its In side down"
                } else if held_for(e.blocked_since, now, release) {
                    self.counters.q_blocked += 1;
                    "blocked"
                } else if e.count != 0 && now - e.bound_at >= release {
                    self.counters.q_not_bound += 1;
                    "not bound"
                } else {
                    continue;
                };
                let who = Some((m, e.incarnation));
                // First what was not sent goes, then the count is let go.
                if self.out(l).is_some_and(|o| o.answered == who || o.synced == who) {
                    self.hang(l, true, now);
                    self.counters.quarantine_out_resets += 1;
                }
                self.entry(l, m).quarantined = true;
                self.live -= e.count;
                self.counters.quarantines += 1;
                eprintln!(
                    "snc: node link: link {l} member {m} incarnation {} quarantined ({why} for T_release), debt {}",
                    e.incarnation, e.count
                );
            }
        }
    }
}

/// This cannot happen.
fn underflow(what: &str, t: Tag, have: u64, n: u64) {
    eprintln!("snc: node link: link {} member {}: {what} underflow (have {have}, ending {n})", t.link, t.member);
    debug_assert!(false, "{what} underflow");
}

#[cfg(test)]
mod model;
