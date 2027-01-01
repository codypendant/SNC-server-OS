//! The admin port of one node (tools/admin_loop.h): one request line per connection, or, after
//! "KEEP 1", one "K <seq> <line>" after another. HEALTH and GAUGES read what the shards publish, so they answer while a
//! shard is stuck; the others ask the shards, one request at a time.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed},
};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use snc_core::account::{self, balance};
use snc_core::tls::{self, Accepted, Chan, Port, Stream};
use snc_core::{HELD, Order, PAUSED, Progress, READS, STALLED, boot_ns, trace};

use crate::audit::{self, AuditDir};
use crate::control::{Desks, Timed};
use crate::gauges::{self, Snapshot};
use crate::moves::{DROPPED, DROPS, Moves};
use crate::worker::{Desk, State};

const READ: Duration = Duration::from_millis(500);
const WRITE: Duration = Duration::from_secs(5);
const LINE_MAX: usize = 64 << 10;
/// A slot's objects come in one line.
const MOVE_MAX: usize = 256 << 20;
/// Connections whose line is incomplete.
const HALF_MAX: usize = 256;
/// Replies on their way.
const OUT_MAX: usize = 64;
/// How long a kept connection may be silent between requests.
const IDLE: Duration = Duration::from_secs(30);
/// The most kept connections without a request, whatever the descriptor limit.
const IDLE_MAX: usize = 64;
/// Of those from one address, with TLS.
const KEPT_EACH: usize = 8;
/// Requests waiting for the one that asks the shards.
const QUEUE_MAX: u64 = 16;

/// An answer that took this long is traced (`SNC_TRACE`).
const SLOW: Duration = Duration::from_millis(20);

/// A witness's PROMOTE is refused (tests).
static HOLD: AtomicBool = AtomicBool::new(false);

/// Until when no connection is accepted (tests).
static ACCEPT_HOLD: AtomicU64 = AtomicU64::new(0);

const STOPPING: &str = "NO stopping";

/// At most `max` connections, oldest first: one more closes the oldest.
#[derive(Default)]
struct Crowd {
    max: usize,
    all: Mutex<VecDeque<(u64, Arc<TcpStream>)>>,
    high: AtomicU64,
    evicted: AtomicU64,
}

impl Crowd {
    fn enter(&self, id: u64, s: &Arc<TcpStream>) {
        let mut all = self.all.lock().unwrap();
        if all.len() >= self.max {
            self.evict(&mut all);
        }
        all.push_back((id, s.clone()));
        self.high.fetch_max(all.len() as u64, Relaxed);
    }

    fn evict(&self, all: &mut VecDeque<(u64, Arc<TcpStream>)>) {
        if let Some((_, s)) = all.pop_front() {
            let _ = s.shutdown(Shutdown::Both);
            self.evicted.fetch_add(1, Relaxed);
        }
    }

    /// False if it was closed for another.
    fn leave(&self, id: u64) -> bool {
        let mut all = self.all.lock().unwrap();
        let was = all.len();
        all.retain(|c| c.0 != id);
        all.len() != was
    }

    fn len(&self) -> usize {
        self.all.lock().unwrap().len()
    }
}

/// Kept connections, least recently used first.
struct Kept {
    /// None with --no-keep.
    idle_max: Option<usize>,
    all: Mutex<Vec<KeptConn>>,
    ok: AtomicU64,
    full: AtomicU64,
    idle_closed: AtomicU64,
    evicted: AtomicU64,
    proto: AtomicU64,
}

struct KeptConn {
    id: u64,
    from: Ipv4Addr,
    s: Arc<TcpStream>,
    idle: bool,
}

impl Kept {
    fn new(on: bool) -> Kept {
        let limits = std::fs::read_to_string("/proc/self/limits").unwrap_or_default();
        let files =
            limits.lines().find_map(|l| l.strip_prefix("Max open files")?.split_whitespace().next()?.parse().ok());
        let idle_max = files.map_or(IDLE_MAX, |n: usize| (n / 16).clamp(1, IDLE_MAX));
        let zero = AtomicU64::default;
        Kept {
            idle_max: on.then_some(idle_max),
            all: Mutex::default(),
            ok: zero(),
            full: zero(),
            idle_closed: zero(),
            evicted: zero(),
            proto: zero(),
        }
    }

    /// False if there are too many, busy ones included, or with TLS too many from there, or its certificate ends soon.
    fn enter(&self, id: u64, c: &Accepted) -> bool {
        let mut all = self.all.lock().unwrap();
        let from = || all.iter().filter(|k| k.from == c.from).count();
        let room = self.idle_max.is_some_and(|max| all.len() < 2 * max)
            && (!tls::on() || from() < KEPT_EACH && c.s.kept_until() > SystemTime::now());
        if room {
            all.push(KeptConn { id, from: c.from, s: c.s.socket().clone(), idle: false });
        }
        if room { &self.ok } else { &self.full }.fetch_add(1, Relaxed);
        room
    }

    /// The most recently used, from before its answer leaves: what the client does next comes after it.
    fn used(&self, id: u64) {
        let mut all = self.all.lock().unwrap();
        if let Some(at) = all.iter().position(|c| c.id == id) {
            all[at..].rotate_left(1);
        }
    }

    /// Too many idle ones close the least recently used.
    fn idle(&self, id: u64) {
        let mut all = self.all.lock().unwrap();
        let Some(c) = all.iter_mut().find(|c| c.id == id) else { return };
        c.idle = true;
        if all.iter().filter(|c| c.idle).count() > self.idle_max.unwrap_or(0) {
            let at = all.iter().position(|c| c.idle).unwrap();
            self.evicted.fetch_add(1, Relaxed);
            let _ = all.remove(at).s.shutdown(Shutdown::Both);
        }
    }

    /// False if it was closed for another.
    fn busy(&self, id: u64) -> bool {
        let mut all = self.all.lock().unwrap();
        all.iter_mut().find(|c| c.id == id).map(|c| c.idle = false).is_some()
    }

    fn leave(&self, id: u64) {
        self.all.lock().unwrap().retain(|c| c.id != id);
    }
}

/// What a node was started as.
pub struct Role {
    /// Durable copies wanted under an OK. 0: in memory.
    pub copies: u8,
    /// It has a standby, or will once it is promoted.
    pub primary: bool,
}

pub struct Node {
    uuid: String,
    desks: Arc<[Desk]>,
    timed: Arc<Timed>,
    progress: Arc<Progress>,
    /// None in memory.
    orders: Option<Sender<Order>>,
    is: Role,
    /// The control plane says who owns what, so a slot can move.
    moves: Option<Moves>,
    audit_dir: Option<AuditDir>,
    debug: bool,
    half: Crowd,
    out: Crowd,
    kept: Kept,
    /// Held by the request that asks the shards.
    turn: Mutex<()>,
    /// Read-held by a request for the shards until its answer is sent.
    serving: RwLock<()>,
    stopping: AtomicBool,
    queue: AtomicU64,
    queue_high: AtomicU64,
    busy: AtomicU64,
    timeouts: AtomicU64,
    write_timeouts: AtomicU64,
    write_failed: AtomicU64,
    accept_fail: AtomicU64,
}

impl Node {
    pub fn new(
        uuid: String,
        (desks, timed, progress): (Arc<[Desk]>, Arc<Timed>, Arc<Progress>),
        orders: Option<Sender<Order>>,
        (is, moves): (Role, Option<Moves>),
        audit_dir: Option<AuditDir>,
        debug: bool,
        keep: bool,
    ) -> Node {
        let zero = AtomicU64::default;
        Node {
            uuid,
            desks,
            timed,
            progress,
            orders,
            is,
            moves,
            audit_dir,
            debug,
            half: Crowd { max: HALF_MAX, ..Crowd::default() },
            out: Crowd { max: OUT_MAX, ..Crowd::default() },
            kept: Kept::new(keep),
            turn: Mutex::default(),
            serving: RwLock::default(),
            stopping: AtomicBool::new(false),
            queue: zero(),
            queue_high: zero(),
            busy: zero(),
            timeouts: zero(),
            write_timeouts: zero(),
            write_failed: zero(),
            accept_fail: zero(),
        }
    }

    /// Returns once the running request is answered and the waiting ones are refused, as are later ones for the shards.
    pub fn stop(&self) {
        self.stopping.store(true, Relaxed);
        self.moves.iter().for_each(Moves::stop);
        std::mem::forget(self.serving.write());
    }
}

pub fn start(listener: TcpListener, node: Node) -> io::Result<Arc<Node>> {
    let mut port = Port::new(listener, "admin", Chan::Admin, tls::MEMBER | tls::OPERATOR)?;
    port.held = || boot_ns() < ACCEPT_HOLD.load(Relaxed);
    let node = Arc::new(node);
    let of = node.clone();
    thread::spawn(move || serve(port, &of));
    Ok(node)
}

fn serve(mut port: Port, node: &Arc<Node>) {
    let mut id = 0u64;
    loop {
        id += 1;
        let Ok(mut c) = port.accept() else {
            node.accept_fail.fetch_add(1, Relaxed);
            node.half.evict(&mut node.half.all.lock().unwrap());
            thread::sleep(Duration::from_millis(10));
            continue;
        };
        node.half.enter(id, c.s.socket());
        let of = node.clone();
        if thread::Builder::new().spawn(move || of.connection(id, &mut c)).is_err() {
            node.half.leave(id);
        }
    }
}

enum Line {
    /// And whether bytes came after it.
    Whole(Vec<u8>, bool),
    TooLong,
    /// And how much of it came.
    Late(usize),
    Gone,
}

fn longest(line: &[u8], moves: bool) -> usize {
    if moves && line.starts_with(b"MOVE ") { MOVE_MAX } else { LINE_MAX }
}

fn read_line(s: &mut Stream, moves: bool) -> Line {
    let end = Instant::now() + READ;
    let mut line = Vec::new();
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Line::Late(line.len());
        }
        let _ = s.socket().set_read_timeout(Some(left));
        match s.read(&mut buf) {
            Ok(0) => return Line::Gone,
            Ok(n) => {
                if let Some(nl) = buf[..n].iter().position(|&c| c == b'\n') {
                    line.extend_from_slice(&buf[..nl]);
                    return Line::Whole(line, nl + 1 < n);
                }
                line.extend_from_slice(&buf[..n]);
                let max = longest(&line, moves);
                if line.len() > max {
                    return if max == LINE_MAX { Line::TooLong } else { Line::Gone };
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return Line::Gone,
        }
    }
}

enum Ask {
    More,
    Wrong,
    Whole { seq: String, line: String },
}

/// "K <seq> <line>\n" and nothing after it. `new`: where what came last begins.
fn kept_request(b: &[u8], new: usize, moves: bool) -> Ask {
    if b[0] != b'K' || b.get(1).is_some_and(|&c| c != b' ') {
        return Ask::Wrong;
    }
    let rest = b.get(2..).unwrap_or_default();
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits > 20 {
        return Ask::Wrong;
    }
    match rest.get(digits) {
        None => return Ask::More,
        Some(b' ') if digits > 0 => {}
        Some(_) => return Ask::Wrong,
    }
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let line = &rest[digits + 1..];
    let seen = new.saturating_sub(digits + 3);
    match line[seen..].iter().position(|&c| c == b'\n').map(|nl| seen + nl) {
        None if b.len() > longest(line, moves) => Ask::Wrong,
        None => Ask::More,
        Some(nl) if nl + 1 < line.len() => Ask::Wrong,
        Some(nl) => Ask::Whole { seq: text(&rest[..digits]), line: text(&line[..nl]) },
    }
}

/// Whether the client sent more, or closed, without waiting for its answer.
fn stray(s: &Stream) -> bool {
    if s.holds() {
        return true;
    }
    let s = s.socket();
    let _ = s.set_nonblocking(true);
    let waiting = !matches!(s.peek(&mut [0]), Err(e) if e.kind() == ErrorKind::WouldBlock);
    let _ = s.set_nonblocking(false);
    waiting
}

fn ms(t: Duration) -> f64 {
    t.as_secs_f64() * 1e3
}

impl Node {
    fn connection(&self, id: u64, c: &mut Accepted) {
        let accepted = Instant::now();
        let line = read_line(&mut c.s, self.moves.is_some());
        let kept = self.half.leave(id);
        let _serving;
        let reply = match line {
            Line::Whole(line, more) if line == b"KEEP 1" && self.kept.idle_max.is_some() => {
                if more {
                    self.kept.proto.fetch_add(1, Relaxed);
                    return;
                }
                if self.kept.enter(id, c) {
                    self.keep(id, c);
                    self.kept.leave(id);
                    let _ = c.s.socket().shutdown(Shutdown::Both);
                    return;
                }
                "NO keep full".into()
            }
            Line::Whole(line, _) => {
                let (reply, serving) = self.answer(&String::from_utf8_lossy(&line), accepted);
                _serving = serving;
                reply
            }
            Line::TooLong => "NO line too long".into(),
            Line::Late(got) => {
                trace::emit(format_args!("admin_read_fail read_ms={:.1} bytes={got}", ms(accepted.elapsed())));
                self.timeouts.fetch_add(u64::from(kept), Relaxed);
                return;
            }
            Line::Gone => return,
        };
        self.send(id, &mut c.s, reply);
    }

    /// False if the client did not take all of it.
    fn send(&self, id: u64, s: &mut Stream, reply: String) -> bool {
        self.out.enter(id, s.socket());
        let out = (reply + "\n").into_bytes();
        let end = Instant::now() + WRITE;
        let mut at = 0;
        let failed = loop {
            let left = end.saturating_duration_since(Instant::now());
            if at == out.len() && !s.owes() || left.is_zero() {
                break false;
            }
            let _ = s.socket().set_write_timeout(Some(left));
            match s.write(&out[at..]) {
                Ok(n) => at += n,
                Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => break true,
            }
        };
        let ok = at == out.len() && !s.owes();
        if self.out.leave(id) && !ok {
            if !failed {
                trace::emit(format_args!("admin_write_timeout sent={at} of={}", out.len()));
            }
            if failed { &self.write_failed } else { &self.write_timeouts }.fetch_add(1, Relaxed);
        }
        ok
    }

    fn keep(&self, id: u64, c: &mut Accepted) {
        let until = c.s.kept_until();
        let mut reply = "OK keep".to_string();
        let mut serving = None;
        let mut buf = vec![0u8; 64 << 10];
        loop {
            self.kept.used(id);
            if !self.send(id, &mut c.s, reply) {
                return;
            }
            drop(serving);
            self.kept.idle(id);
            let (mut got, mut end) = (Vec::new(), Instant::now() + IDLE);
            let (seq, line) = loop {
                let new = got.len();
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    let late = if got.is_empty() { &self.kept.idle_closed } else { &self.timeouts };
                    if !got.is_empty() {
                        let read = ms(end.elapsed() + READ);
                        trace::emit(format_args!("admin_read_fail kept read_ms={read:.1} bytes={}", got.len()));
                    }
                    late.fetch_add(u64::from(self.kept.busy(id)), Relaxed);
                    return;
                }
                let _ = c.s.socket().set_read_timeout(Some(left));
                match c.s.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => {
                        if got.is_empty() {
                            end = Instant::now() + READ;
                            if !self.kept.busy(id) || !c.s.may_stay(until, "on the admin port") {
                                return;
                            }
                        }
                        got.extend_from_slice(&buf[..n]);
                    }
                    Err(e)
                        if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                    {
                        continue;
                    }
                    Err(_) => return,
                }
                match kept_request(&got, new, self.moves.is_some()) {
                    Ask::More => {}
                    Ask::Whole { seq, line } => break (seq, line),
                    Ask::Wrong => {
                        self.kept.proto.fetch_add(1, Relaxed);
                        return;
                    }
                }
            };
            let answer;
            (answer, serving) = self.answer(&line, Instant::now());
            reply = format!("{seq} {answer}");
            if stray(&c.s) {
                self.kept.proto.fetch_add(1, Relaxed);
                return;
            }
        }
    }

    /// `since`: when the request came.
    fn answer(&self, line: &str, since: Instant) -> (String, Option<RwLockReadGuard<'_, ()>>) {
        let (verb, arg) = line.split_once(' ').map_or((line, None), |(v, a)| (v, Some(a)));
        let shown = line.chars().take(16).collect::<String>();
        let inline = match (verb, arg) {
            ("HEALTH", None) => Some(self.health()),
            ("GAUGES", _) => Some(self.gauges(arg.unwrap_or_default())),
            ("DEBUG", Some(a)) if self.debug => Some(self.debug(a)),
            _ => None,
        };
        if let Some(reply) = inline {
            if since.elapsed() >= SLOW {
                trace::emit(format_args!("admin_inline_slow verb={shown} total_ms={}", since.elapsed().as_millis()));
            }
            return (reply, None);
        }
        let Ok(serving) = self.serving.try_read() else { return (STOPPING.into(), None) };
        if let (Some(moves), "MOVE", Some(a)) = (&self.moves, verb, arg) {
            let run = Instant::now();
            trace::emit(format_args!("admin_move_in verb={a:.24} bytes={}", line.len()));
            let reply = moves.answer(a, || self.role_in_moves());
            trace::emit(format_args!(
                "admin_move_out verb={a:.24} handle_ms={:.1} reply={reply:.40}",
                ms(run.elapsed())
            ));
            return (reply, Some(serving));
        }
        // One place is kept for the request that has its turn.
        let before = self.queue.fetch_add(1, Relaxed);
        let reply = if before > QUEUE_MAX {
            self.busy.fetch_add(1, Relaxed);
            "NO busy".into()
        } else {
            self.queue_high.fetch_max(before.max(1), Relaxed);
            let _turn = self.turn.lock().unwrap();
            let run = Instant::now();
            let reply = match (verb, arg) {
                _ if self.stopping.load(Relaxed) => STOPPING.into(),
                ("STATUS", None) => self.status(),
                ("RESOURCES", None) => self.resources(),
                ("AUDIT", _) => self.audit(arg.unwrap_or_default()),
                ("PROMOTE", _) if !self.progress.standby.load(Relaxed) => "NO not a standby".into(),
                ("PROMOTE", _) => match self.may_promote(arg) {
                    Err(no) => format!("NO {no}"),
                    Ok((term, force)) => {
                        let order = Order::Promote { term, force };
                        let _ = self.orders.as_ref().map(|to| to.send(order)); // nobody is there once it stops
                        "OK".into()
                    }
                },
                _ => "NO unknown request".into(),
            };
            if since.elapsed() >= SLOW {
                let (total, queue, run) = (ms(since.elapsed()), ms(run - since), ms(run.elapsed()));
                trace::emit(format_args!(
                    "admin_heavy_slow verb={shown} total_ms={total:.1} queue_ms={queue:.1} run_ms={run:.1}"
                ));
            }
            reply
        };
        self.queue.fetch_sub(1, Relaxed);
        (reply, Some(serving))
    }

    /// With witnesses, a request is of one of them, `<term> <uuid>`, or of an operator, `FORCE <term>`.
    fn may_promote(&self, arg: Option<&str>) -> Result<(u64, bool), String> {
        let next = self.progress.term.load(Relaxed) + 1;
        if !self.progress.record.asked.load(Relaxed) {
            return if arg.is_none() { Ok((next, false)) } else { Err("unknown request".into()) };
        }
        let words: Vec<&str> = arg.unwrap_or_default().split_ascii_whitespace().collect();
        let (force, named, space) = match words[..] {
            ["FORCE", term] => (true, term, None),
            [term, space] => (false, term, Some(space)),
            _ => (false, "", None),
        };
        if !(1..=20).contains(&named.len()) || !named.bytes().all(|b| b.is_ascii_digit()) {
            return Err("PROMOTE <term> <uuid>, or PROMOTE FORCE <term>".into());
        }
        if named.parse() != Ok(next) || next == u64::MAX {
            return Err(format!("term {named} is not this node's term + 1"));
        }
        if space.is_some_and(|s| s != self.uuid) {
            return Err("another space".into());
        }
        if !force && HOLD.load(Relaxed) {
            return Err("held (DEBUG PROMOTE-HOLD)".into());
        }
        if !force && !crate::control::is_proven(&Desks(self.desks.clone())) {
            return Err(crate::control::UNPROVEN.into());
        }
        Ok((next, force))
    }

    fn role_in_moves(&self) -> char {
        match self.role() {
            _ if self.progress.promoting.load(Relaxed) => 'm',
            'n' => 'p',
            role => role,
        }
    }

    fn health(&self) -> String {
        let mut stall = (0, 0);
        for (i, d) in self.desks.iter().enumerate() {
            let ns = d.board.stall_ns();
            if ns > stall.0 {
                stall = (ns, i);
            }
        }
        let at = |a: &AtomicU64| a.load(Relaxed);
        let p = &self.progress;
        let shards: Vec<Snapshot> = self.desks.iter().map(|d| d.board.read()).collect();
        let most = |name| shards.iter().map(|s| s.of(name)).max().unwrap_or(0);
        // The one whose part is least far.
        let slow = shards.iter().enumerate().filter(|(_, s)| s.of("ckpt_phase") != 0);
        let slow = slow.min_by_key(|(_, s)| s.of("ckpt_phase"));
        let slow_shard = slow.map_or(String::new(), |(i, s)| {
            format!(" ckpt_slow_shard={i} ckpt_slow_phase={}", gauges::phase_name(s.of("ckpt_phase")))
        });
        let (sync_active, sync_waiting) = p.tokens.now();
        let cert = if tls::on() { format!(" cert_days={}", tls::cert_days()) } else { String::new() };
        format!(
            "role={} term={} uuid={} epoch={} leases={} shards={} stall_ms={} stall_shard={} main_ms=0 adm_q={} adm_q_hw={} \
             adm_busy={} adm_half={} adm_half_hw={} adm_evicted={} adm_timeouts={} ckpt={} ckpt_age_ms={} \
             ckpt_last_ms={} ckpt_done={} ckpt_state={} ckpt_past_target={} ckpt_catchup={} ckpt_io=dsync \
             ckpt_sync_writes=0{slow_shard} ckpt_sync_k={} ckpt_sync_active={sync_active} \
             ckpt_sync_waiting={sync_waiting} ckpt_slow_sync={} adm_out={} adm_out_hw={} adm_write_timeouts={} adm_write_failed={} adm_write_evicted={} adm_accept_fail={} adm_kept={} \
             adm_keep_ok={} adm_keep_full={} adm_kept_idle_closed={} adm_kept_evicted={} adm_kept_proto={}{cert}",
            self.role(),
            at(&p.term),
            self.uuid,
            at(&p.epoch),
            self.leases(),
            self.desks.len(),
            stall.0 / 1_000_000,
            stall.1,
            at(&self.queue).saturating_sub(1),
            at(&self.queue_high),
            at(&self.busy),
            self.half.len(),
            at(&self.half.high),
            at(&self.half.evicted),
            at(&self.timeouts),
            gauges::node_phase(p),
            gauges::age_ms(at(&p.started_ns)),
            at(&p.last_total_us) / 1000,
            at(&p.completed),
            ["ok", "warn", "degraded"][most("ckpt_age_state") as usize],
            most("ckpt_past_target"),
            most("ckpt_mode"),
            p.tokens.limit,
            ["none", "token", "syncing"][slow.map_or(0, |(_, s)| s.of("ckpt_sync_state")) as usize],
            self.out.len(),
            at(&self.out.high),
            at(&self.write_timeouts),
            at(&self.write_failed),
            at(&self.out.evicted),
            at(&self.accept_fail),
            self.kept.all.lock().unwrap().len(),
            at(&self.kept.ok),
            at(&self.kept.full),
            at(&self.kept.idle_closed),
            at(&self.kept.evicted),
            at(&self.kept.proto),
        )
    }

    fn gauges(&self, arg: &str) -> String {
        let n = self.desks.len();
        let shards = if arg.is_empty() {
            if n > 8 {
                return format!("NO GAUGES <shard> needed above 8 shards, shard < {n}");
            }
            0..n
        } else {
            let digits = arg.trim_start_matches([' ', '\t', '\x0b', '\x0c', '\r']);
            match digits.parse::<usize>() {
                Ok(s) if s < n => s..s + 1,
                _ => return format!("NO GAUGES [shard], shard < {n}"),
            }
        };
        let (p, at) = (&self.progress, |a: &AtomicU64| a.load(Relaxed));
        let mut out = format!(
            "shards={n} ckpt={} ckpt_seq={} ckpt_age_ms={} ckpt_last_ms={} ckpt_last_shards_ms={} \
             ckpt_last_commit_ms={} ckpt_last_reclaim_ms={} ckpt_done={}",
            gauges::node_phase(p),
            at(&p.seq),
            gauges::age_ms(at(&p.started_ns)),
            at(&p.last_total_us) / 1000,
            at(&p.last_shards_us) / 1000,
            at(&p.last_commit_us) / 1000,
            at(&p.last_reclaim_us) / 1000,
            at(&p.completed),
        );
        let (t, (active, waiting)) = (&p.tokens, p.tokens.now());
        let _ = write!(
            out,
            " sync_tokens_k={} sync_tokens_requests={} sync_tokens_grants={} sync_tokens_releases={} \
             sync_tokens_active={active} sync_tokens_waiting={waiting} sync_tokens_active_peak={} \
             sync_tokens_waiting_peak={} sync_tokens_wait_max_us={} syncs_inflight={} syncs_inflight_peak={}",
            t.limit,
            at(&t.requests),
            at(&t.grants),
            at(&t.releases),
            at(&t.active_peak),
            at(&t.waiting_peak),
            at(&t.wait_max_us),
            at(&t.inflight),
            at(&t.inflight_peak),
        );
        for s in shards {
            self.desks[s].board.print(s, p.start_lsn[s].load(Relaxed), &mut out);
        }
        out
    }

    fn leases(&self) -> String {
        let (lo, hi) = *self.progress.block.lock().unwrap();
        format!("{lo}-{hi}")
    }

    fn role(&self) -> char {
        match self.is {
            _ if self.progress.standby.load(Relaxed) => 's',
            _ if self.progress.fenced.load(Relaxed) => 'f',
            Role { primary: true, .. } => 'p',
            _ => 'n',
        }
    }

    fn status(&self) -> String {
        let term = self.progress.term.load(Acquire);
        let (mut waiting, mut live, mut proven, mut alone, mut both, mut waits, mut blocked) = (0, 0, 0, 0, 0, 0, 0);
        let mut unproven = 0;
        for d in self.desks.iter() {
            let ask = |s: &mut State| {
                let (link, pair) = (s.shard.link().unwrap_or_default(), s.shard.pair());
                (s.shard.stats().waiters, link, pair, s.shard.unproven())
            };
            let (waiters, link, pair, slots) = d.ask(ask);
            unproven += slots;
            let pair = pair.unwrap_or_default();
            waiting += waiters;
            live += usize::from(link.live || pair.live);
            proven += usize::from(link.proven);
            alone += usize::from(pair.alone);
            both += usize::from(pair.both);
            waits += usize::from(pair.waits);
            blocked += usize::from(pair.blocked);
        }
        let (n, role) = (self.desks.len(), self.role());
        if self.progress.term.load(Acquire) != term {
            proven = 0; // of which term is not known
        }
        let both = if role == 's' { proven == n && live == n } else { role != 'f' && both == n };
        let achievable = match role {
            _ if self.is.copies == 0 => "none",
            's' | 'f' => "wait",
            _ if waits != 0 => "wait",
            _ if both => "ha",
            _ => "local",
        };
        format!(
            "role={role} term={} uuid={} shards={n} live={live} degraded={alone} blocked={blocked} epoch={} leases={} unproven={unproven} \
             proven={} min_copies={} achievable={achievable} writes_waiting={waiting} reduced={}",
            term,
            self.uuid,
            self.progress.epoch.load(Relaxed),
            self.leases(),
            u8::from(proven == n),
            self.is.copies,
            u8::from(self.is.copies == 2 && !both),
        )
    }

    fn resources(&self) -> String {
        let (mut heap, mut waiters, mut overflow, mut undurable, mut emits, mut held) = (0, 0, 0, 0, 0, 0);
        let (mut kept, mut unacked, mut alone, mut blocked) = (0, 0, 0, 0);
        for d in self.desks.iter() {
            let one = d.ask(|s| {
                let log = s.shard.wal().map_or(0, |w| w.next_lsn() - 1 - w.durable_lsn());
                let emits = (s.shard.follow_ups().counts().now, s.shard.follow_ups().held());
                let pair = s.shard.pair().unwrap_or_default();
                (s.shard.heap_live(), s.shard.stats().waiters, s.overflow(), log, emits, pair)
            });
            kept += one.5.kept_bytes;
            unacked += one.5.unacked;
            alone += u32::from(one.5.alone);
            blocked += u32::from(one.5.blocked);
            heap += one.0;
            waiters += one.1;
            overflow += one.2;
            undurable += one.3;
            emits += one.4.0;
            held += one.4.1;
        }
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let kb = |key| -> i64 {
            let line = status.lines().find_map(|l| l.strip_prefix(key));
            line.and_then(|l| l.split_whitespace().next()?.parse().ok()).unwrap_or(-1)
        };
        format!(
            "rss_kb={} hwm_kb={} heap_live={heap} waiters={waiters} overflow={overflow} emits_in_flight={emits} emits_held={held} \
             repl_retained={kept} wal_unacked={unacked} wal_undurable={undurable} blocked={blocked} degraded={alone} \
             disk_readers={} disk_queued={} disk_queued_hwm={} disk_started={} disk_stopped_on_cancel={} \
             ckpt_running={} ckpts={}",
            kb("VmRSS:"),
            kb("VmHWM:"),
            READS.now.load(Relaxed),
            READS.queued.load(Relaxed),
            READS.queued_peak.load(Relaxed),
            READS.started.load(Relaxed),
            READS.cancelled.load(Relaxed),
            u8::from(self.timed.running.load(Relaxed)),
            self.timed.done.load(Relaxed),
        )
    }

    /// The accounts served: how many, their total and what they have open; with a name, each one's balance too, in that file.
    fn audit(&self, name: &str) -> String {
        let to = match (&self.audit_dir, name) {
            (_, "") => None,
            (None, _) => return "NO AUDIT NAME needs --audit-dir on this node".into(),
            (_, n) if !audit::name_ok(n) => {
                return "NO AUDIT NAME is a file name in --audit-dir: 1-128 of A-Z a-z 0-9 . _ - and no leading '.'"
                    .into();
            }
            (dir, _) => dir.as_ref(),
        };
        let list = to.is_some();
        let (mut accounts, mut total, mut open, mut text) = (0u64, 0i64, 0u64, String::new());
        let (mut held, mut misrouted) = (0, 0);
        for d in self.desks.iter() {
            let (n, sum, pending, some, lost) = d.ask(move |s| {
                let (mut n, mut sum, mut open, mut text) = (0u64, 0i64, 0u64, String::new());
                // A standby serves none of its accounts.
                let served = s
                    .shard
                    .objects()
                    .filter(|(id, o)| o.type_id == account::TYPE_ID && !s.shard.is_standby() && s.shard.serves(**id));
                for (id, o) in served {
                    let cents = balance(&o.payload).0;
                    n += 1;
                    sum = sum.wrapping_add(cents);
                    open += account::open_transfers(&o.payload);
                    if list {
                        let _ = writeln!(text, "{id} {cents}");
                    }
                }
                let c = s.shard.follow_ups().counts();
                (n, sum, open, text, (c.held, c.misrouted))
            });
            accounts += n;
            total = total.wrapping_add(sum);
            open += pending;
            text += &some;
            (held, misrouted) = (held + lost.0, misrouted + lost.1);
        }
        match to.map_or(Ok(()), |dir| dir.write(name, &text)) {
            Ok(()) => {
                format!("AUDIT {accounts} {total} {open} {} {held} {misrouted}", self.progress.epoch.load(Relaxed))
            }
            Err(no) => no,
        }
    }

    fn debug(&self, what: &str) -> String {
        for (verb, to, said) in [
            ("REPL-PAUSE", &PAUSED, Some(["resumed", "paused"])),
            ("CATCHUP-STALL", &STALLED, None),
            ("PROMOTE-HOLD", &HOLD, None),
        ] {
            let on = what.strip_prefix(verb).and_then(|on| [" 0", " 1"].iter().position(|o| *o == on));
            if let Some(on) = on {
                to.store(on == 1, Relaxed);
                if let Some(said) = said {
                    crate::say(format_args!("debug: replication {}", said[on]));
                }
                return "OK".into();
            }
        }
        if let Some(what) = what.strip_prefix("CKPT-HOLD ") {
            match what {
                "commit 1" | "commit 0" => HELD.commit.store(what.ends_with('1'), Relaxed),
                "sync 1" | "sync 0" => HELD.sync.store(what.ends_with('1'), Relaxed),
                "?" => {}
                _ => return "NO DEBUG CKPT-HOLD commit|sync 1|0, or ?".into(),
            }
            return format!("OK at_commit={}", u8::from(HELD.reached.load(Relaxed)));
        }
        if let Some(ms) = what.strip_prefix("ACCEPT-HOLD ") {
            let Some(ms) = ms.trim().parse().ok().filter(|&ms: &u64| ms <= 600_000) else {
                return "NO DEBUG ACCEPT-HOLD <ms>".into();
            };
            ACCEPT_HOLD.store(boot_ns() + ms * 1_000_000, Relaxed);
            crate::say(format_args!("debug: admin accept held for {ms} ms"));
            return "OK".into();
        }
        if let ("DROP-ANSWERS 1" | "DROP-ANSWERS 0", yes) = (what, what.ends_with('1')) {
            DROPS.store(yes, Relaxed);
            crate::say(format_args!("debug: answers {}", if yes { "dropped" } else { "sent" }));
            return format!("OK dropped={}", DROPPED.load(Relaxed));
        }
        if let (Some(moves), Some(what)) = (&self.moves, what.strip_prefix("MOVE-STOP ")) {
            return moves.halt(what);
        }
        let Some(stall) = what.strip_prefix("STALL ") else {
            return "NO unknown request".into();
        };
        let mut n = stall.split_whitespace().map(|n| n.parse::<usize>().ok());
        match (n.next().flatten(), n.next().flatten()) {
            (Some(shard), Some(ms)) if shard < self.desks.len() && ms <= 600_000 => {
                self.desks[shard].post(move |_| {
                    let end = Instant::now() + Duration::from_millis(ms as u64);
                    while Instant::now() < end {
                        std::hint::spin_loop();
                    }
                });
                crate::say(format_args!("debug: stalling shard {shard} for {ms} ms"));
                "OK".into()
            }
            _ => "NO DEBUG STALL <shard> <ms>".into(),
        }
    }
}
