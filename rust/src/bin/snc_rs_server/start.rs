//! What a node asks before it opens its directory: its witnesses, who is primary; the other node, whether it is; and a
//! primary its standby, whether that holds more (docs/AFR_RESTART_YIELD_BUILD_PLAN.md, docs/AFR_EMPTY_PRIMARY.md,
//! docs/LEGACY_ROLE.md). The exit statuses tell a supervisor which way a refused start went.

use std::fs;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use snc_core::lease::ask;
use snc_core::wal::strerror;
use snc_core::witness::net::resolve;
use snc_core::{Adopt, Config, OpenError, Probe, hold, lock, read_superblock};

use crate::flags::{Flags, Rejoin, Role};
use crate::plane::Control;
use crate::witnesses::{Named, Witnesses};
use crate::{refuse, say};

/// They agree with each other first, and another start is only as good as this answer.
const PATIENCE: Duration = Duration::from_secs(4);
const DAMAGED: i32 = 1;
const USAGE: i32 = 2;
const NO_RECORD: i32 = 5;
const OTHER_PRIMARY: i32 = 6;
const NO_PROOF: i32 = 7;
const HELD: i32 = 8;
const STANDBY_AHEAD: i32 = 9;
const CONFLICT: i32 = 10;
const NO_STANDBY: i32 = 11;
const EMPTIED: i32 = 12;

macro_rules! stop {
    ($status:expr, $($why:tt)*) => {{
        eprintln!($($why)*);
        exit($status)
    }};
}

fn hex(uuid: &[u8; 16]) -> String {
    uuid.iter().map(|b| format!("{b:02x}")).collect()
}

fn record(who: &Witnesses, what: &str) -> Named {
    for i in 0.. {
        match who.record(PATIENCE) {
            Ok(n) => return n,
            Err(why) if i == 4 => stop!(NO_RECORD, "{what}: {why}; not starting"),
            Err(_) => sleep(Duration::from_millis(200)),
        }
    }
    unreachable!()
}

/// The group has data, this directory has none (AFR-R-59).
fn emptied(n: &Named) -> ! {
    stop!(
        EMPTIED,
        "restart: the witnesses name this node primary at term {}, but its data directory has no superblock (a lost or \
         unmounted disk?); not starting. The standby may hold the only copy: do not clear or reseed it. See \
         docs/REPLICATION.md, \"Emptied primary\"",
        n.term
    )
}

/// What another node says of itself.
struct Peer {
    role: String,
    space: String,
    term: String,
    said: String,
}

fn peer(at: &SocketAddr) -> Option<Peer> {
    const WAIT: Duration = Duration::from_millis(500);
    let once = || {
        let said = ask(at, "HEALTH\n", WAIT).ok()?;
        if said.starts_with("role=") { Some(said) } else { ask(at, "STATUS\n", WAIT).ok() }
    };
    let said = (0..5).find_map(|_| {
        once().or_else(|| {
            sleep(Duration::from_millis(100));
            None
        })
    })?;
    let field = |k: &str| said.split_ascii_whitespace().find_map(|w| w.strip_prefix(k)).unwrap_or_default().to_string();
    Some(Peer { role: field("role="), space: field("uuid="), term: field("term="), said: said.trim_end().into() })
}

/// If the other node serves this space as its primary, it was promoted while this one was away. So this one's data is
/// behind or another, and it becomes that one's standby, seeded from it.
fn rejoin(flags: &mut Flags, to: Rejoin, who: &mut Witnesses) {
    let dir = flags.data_dir.as_deref();
    // Until it is moved: a server that runs in it would go on under the old name.
    let held = dir.and_then(|d| match lock(d) {
        Ok(held) => Some(held),
        Err(OpenError::Io(e)) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => refuse(e, dir),
    });
    let own = dir.map_or(Ok(None), read_superblock).unwrap_or_else(|e| refuse(e, dir));
    let space = match (own, flags.space_uuid) {
        (_, Some(mapped)) if flags.control.is_some() => mapped,
        (Some(sb), Some(given)) if given != sb.uuid => {
            stop!(USAGE, "--rejoin: --space-uuid is not this data directory's space")
        }
        (Some(sb), _) => sb.uuid,
        (None, Some(given)) => given,
        (None, None) => {
            stop!(USAGE, "--rejoin on a data directory with no space needs --space-uuid (the space to rejoin)")
        }
    };
    who.space = hex(&space);
    // With witnesses the record decides, never the other node's silence.
    let mut named = None;
    if !who.all.is_empty() {
        let n = record(who, "rejoin");
        if n.space != "-" {
            let term = own.map_or(0, |sb| sb.term);
            if n.here && own.is_none() {
                emptied(&n);
            }
            if n.here && n.term != term {
                stop!(
                    NO_PROOF,
                    "rejoin: the witnesses name this node primary at term {0}, this directory is at term {term}: a \
                     decided promotion with no proof in this process; not starting. Start it with --standby, then \
                     PROMOTE FORCE {0} on its admin port (possible loss of acknowledged writes)",
                    n.term
                );
            }
            named = Some(n);
        }
    }
    let peer = peer(&to.admin);
    let primary = peer.as_ref().filter(|p| ["p", "n"].contains(&p.role.as_str()) && p.space == who.space);
    let is = match &peer {
        None => "unreachable".into(),
        Some(p) if p.role.is_empty() => "unknown".into(),
        Some(p) if p.role == "s" => "a standby".into(),
        Some(p) if primary.is_some() => format!("primary at term {}", p.term),
        Some(_) => "not primary".to_string(),
    };
    if let Some(n) = named {
        let as_named = primary.is_some_and(|p| p.term == n.term.to_string());
        if if n.here { primary.is_some() } else { !as_named } {
            let whom = if n.here { "this node" } else { "the other node" };
            stop!(
                OTHER_PRIMARY,
                "rejoin: the witnesses name {whom} primary at term {}, and the other node is {is}; not starting",
                n.term
            );
        }
    }
    let Some(primary) = primary else {
        return say(format_args!("rejoin: the other node is {is}; starting as primary"));
    };
    if flags.resume.is_some() {
        stop!(
            USAGE,
            "--resume-single-copy: the other node is primary at term {}, so this one would rejoin as its standby; \
             refused before anything moves",
            primary.term
        );
    }
    if let Some(dir) = dir.filter(|d| d.try_exists().unwrap_or(true)) {
        if held.is_none() {
            stop!(
                DAMAGED,
                "rejoin: data directory {} appeared while the other node was asked; not starting",
                dir.display()
            );
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let aside = format!("{}.stale-{now}", dir.display());
        if let Err(e) = fs::rename(dir, &aside) {
            stop!(DAMAGED, "rejoin: cannot move the data directory aside: {}", strerror(&e));
        }
        say(format_args!("rejoin: the other node is primary; old data moved to {aside}"));
    }
    if let Some(dir) = dir {
        flags.links.goes_on_from(&aside(dir));
    }
    say(format_args!("rejoin: starting as its standby, seeded from {}", to.seed.rsplit('@').next().unwrap()));
    flags.space_uuid = Some(space);
    flags.standby = Some(to.port);
    flags.seed_from = Some(to.seed);
}

/// Every directory that was moved out of this one's place.
fn aside(dir: &Path) -> Vec<PathBuf> {
    let name = format!("{}.stale-", dir.file_name().unwrap_or_default().to_string_lossy());
    let beside = dir.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let all = fs::read_dir(beside).into_iter().flatten().filter_map(|e| Some(e.ok()?.path()));
    all.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&name))).collect()
}

/// Decides how this node starts, and has `cfg` ask what can only be asked once the log is read. The version of the NOT
/// READY that is then recorded for this start; 0: none.
pub fn decide(flags: &mut Flags, who: &mut Witnesses, cfg: &mut Config) -> Arc<AtomicU64> {
    let dir = flags.data_dir.clone();
    let watched = !who.all.is_empty();
    if let Some(at) = dir.as_ref().map(|d| d.join("ha-hold")).filter(|p| watched && p.exists()) {
        stop!(
            HELD,
            "ha-hold: {} is present (this node held for a conflict with its standby); not starting until an operator \
             removes it",
            at.display()
        );
    }
    let other = flags.rejoin.as_ref().map(|r| r.admin);
    if flags.standby.is_none()
        && flags.adopt != Some(Role::Primary)
        && let Some(to) = flags.rejoin.take()
    {
        rejoin(flags, to, who);
    }
    let mut compares = false;
    let mut request = None;
    match (&dir, flags.standby) {
        (Some(dir), None) if watched && flags.replica.is_some() => {
            let first = flags.debug_admin.then(|| std::env::var("SNC_DEBUG_SB_FIRST_READ").ok()).flatten();
            let found = match first.as_deref() {
                Some("fail") => Err("debug: first read fails".into()),
                Some("none") => Ok(None),
                _ => read_superblock(dir).map_err(|e| crate::text(e, Some(dir))),
            };
            let found =
                found.unwrap_or_else(|why| stop!(DAMAGED, "restart: cannot read the superblock ({why}); not starting"));
            cfg.expect_new = found.is_none();
            compares = found.is_some();
            // The map names the space before there is one here.
            let mapped = flags.space_uuid.filter(|_| flags.control.is_some());
            if let Some(space) = mapped.or(found.map(|sb| sb.uuid)) {
                who.space = hex(&space);
                let n = record(who, "restart");
                let learned = n.space != "-";
                if learned && n.here && found.is_none() {
                    emptied(&n);
                }
                let term = found.map_or(0, |sb| sb.term);
                if learned && !(n.here && n.term == term) {
                    let whom = if n.here { "this node" } else { "the other node" };
                    stop!(
                        OTHER_PRIMARY,
                        "restart: the witnesses name {whom} primary at term {}, this directory is at term {}; not \
                         starting (start it with --rejoin)",
                        n.term,
                        term
                    );
                }
                if !learned && flags.resume.is_some() {
                    stop!(
                        USAGE,
                        "--resume-single-copy: the witnesses have no record naming this node primary; refused"
                    );
                }
                if learned {
                    if let Some(t) = flags.resume.filter(|&t| t != n.term) {
                        stop!(
                            USAGE,
                            "--resume-single-copy {t}: the witnesses name this node primary at term {}, this \
                             directory's term; refused",
                            n.term
                        );
                    }
                    request = Some(format!("NOTREADY {} {}{} after={}\n", n.space, n.term, who.group, n.version));
                }
            }
        }
        (_, Some(_)) if watched => {
            if let Some(space) = &flags.space_uuid {
                who.space = hex(space);
                known_to(who);
            }
        }
        _ => {}
    }
    if flags.resume.is_some() && !compares {
        stop!(
            USAGE,
            "--resume-single-copy: needs a primary's directory with --replica-of and --witness, named by the \
             witnesses' record; refused"
        );
    }
    let begun = Arc::new(AtomicU64::new(0));
    if let Some(dir) = dir.filter(|_| compares) {
        let (all, resume, begun) = (who.all.clone(), flags.resume.is_some(), begun.clone());
        let debug = |k| flags.debug_admin && std::env::var_os(k).is_some();
        let hooks = Hooks { write_fails: debug("SNC_DEBUG_HOLD_WRITE_FAIL"), crash: debug("SNC_DEBUG_HOLD_CRASH") };
        cfg.compared = Some(Arc::new(move |seen: &[Probe]| {
            compared(seen, &dir, &all, request.as_deref(), resume, &hooks, &begun)
        }));
    }
    cfg.adopt = flags.adopt.map(|role| match role {
        Role::Standby => Adopt::Standby,
        Role::Primary => {
            let group = Group::of(flags, other);
            Adopt::Primary(Arc::new(move |space, term| judge(&group, space, term)))
        }
    });
    begun
}

/// A standby whose endpoint most witnesses do not dial could never be promoted.
fn known_to(who: &Witnesses) {
    let line = who.slot();
    let said: Vec<String> = who.all.iter().filter_map(|w| ask(w, &line, PATIENCE).ok()).collect();
    let ambiguous = said.iter().filter(|s| s.trim_end() == "NO ambiguous identity").count();
    if ambiguous > 0 && said.iter().filter(|s| s.starts_with("SLOT ")).count() <= who.all.len() / 2 {
        stop!(
            NO_RECORD,
            "snc_server: ambiguous identity: {ambiguous} of {} witnesses dial neither or both of their nodes at this \
             node's admin endpoint (--admin-endpoint); not starting",
            who.all.len()
        );
    }
}

/// Failures that a test asks for.
struct Hooks {
    write_fails: bool,
    crash: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// With so many shards of the standby silent.
    Serve(usize),
    /// Neither holds all that the other does.
    Conflict(String),
    Ahead(String),
    Silent(usize),
}

fn classify(seen: &[Probe], resume: bool) -> Verdict {
    let (mut conflict, mut ahead, mut silent) = (None, None, 0);
    for (s, p) in seen.iter().enumerate() {
        let Some(g) = p.standby else {
            silent += 1;
            continue;
        };
        let last = g.next_lsn.wrapping_sub(1);
        let at = |what: String| Some(format!("shard {s} {what}"));
        if g.status != 0 {
            conflict = at(format!("standby refused this primary (status {})", g.status));
        } else if g.next_lsn > p.next_lsn {
            ahead = ahead.or_else(|| at(format!("at LSN {} (standby {last})", p.next_lsn)));
        } else if g.next_lsn <= 1 {
        } else if g.last_crc == 0 {
            conflict = at(format!("standby's record {last} is unverified (unknown crc)"));
        } else if p.here != Some(g.last_crc) {
            let how = if p.here.is_some() { "differs from the standby's" } else { "is not here to compare" };
            conflict = at(format!("record {last} {how}"));
        }
    }
    match (conflict, ahead) {
        (Some(why), _) => Verdict::Conflict(why),
        (_, Some(why)) => Verdict::Ahead(why),
        _ if silent > 0 && !resume => Verdict::Silent(silent),
        _ => Verdict::Serve(silent),
    }
}

fn compared(
    seen: &[Probe],
    dir: &Path,
    all: &[SocketAddr],
    request: Option<&str>,
    resume: bool,
    hooks: &Hooks,
    begun: &AtomicU64,
) {
    // Only one names the version, so any witness that answers may record it.
    let not_ready = || {
        let first = |r| all.iter().find_map(|w| ask(w, r, Duration::from_millis(1500)).ok());
        request.map(|r| first(r).unwrap_or_default().trim_end().to_string())
    };
    let shards = seen.len();
    match classify(seen, resume) {
        Verdict::Conflict(why) => {
            let at = dir.join("ha-hold");
            let fails = Err(std::io::Error::from_raw_os_error(5));
            let held = if hooks.write_fails { fails } else { hold(&at, &why) };
            if let Err(e) = held {
                stop!(
                    DAMAGED,
                    "restart: conflict ({why}) and {} could not be written durably ({}); not starting",
                    at.display(),
                    strerror(&e)
                );
            }
            eprintln!("restart: conflict with the standby ({why}): held ({}); recording NOT READY", at.display());
            if hooks.crash {
                exit(99);
            }
            if let Some(said) = not_ready().filter(|s| !s.is_empty()) {
                eprintln!("restart: NOT READY: {said}");
            }
            exit(CONFLICT)
        }
        Verdict::Ahead(why) => stop!(
            STANDBY_AHEAD,
            "restart: standby ahead on {why}: yielding to it{}",
            if resume { " (--resume-single-copy refused)" } else { "" }
        ),
        Verdict::Silent(n) => stop!(
            NO_STANDBY,
            "restart: the standby did not answer on {n} of {shards} shards: not serving (never on a timeout); the \
             supervisor retries"
        ),
        Verdict::Serve(0) => {}
        Verdict::Serve(n) => say(format_args!(
            "restart: --resume-single-copy with the standby unanswered on {n} of {shards} shards and behind or equal on \
             the rest: serving as a single copy; acknowledged writes may be lost (G-35)"
        )),
    }
    // Before any link opens: a READY from before this start must not let them promote the standby that this process is
    // about to prove, while they still see it silent.
    let Some(said) = not_ready() else { return };
    let digits = said.strip_prefix("OK v=").map(|v| v.split(|c: char| !c.is_ascii_digit()).next().unwrap_or_default());
    let Some(v) = digits.and_then(|d| d.parse().ok()) else {
        let status = if said.starts_with("NO term") { OTHER_PRIMARY } else { NO_RECORD };
        let said = if said.is_empty() { "no witness answered" } else { &said };
        stop!(status, "restart: NOT READY not recorded ({said}); not starting");
    };
    begun.store(v, Relaxed);
    say(format_args!("witness: recorded NOT READY (this primary started) at v={v}"));
}

/// The other nodes that may be the primary.
struct Group {
    /// Each as it is named, and where it is if that is known.
    others: Vec<(String, Option<SocketAddr>)>,
    /// What the map calls this group's.
    space: Option<[u8; 16]>,
    stored: bool,
    /// One has no admin port in the map.
    unknown: bool,
}

impl Group {
    fn of(flags: &Flags, other: Option<SocketAddr>) -> Group {
        let mut g = Group { others: Vec::new(), space: None, stored: false, unknown: false };
        if let Some(Control { seat, .. }) = &flags.control {
            (g.space, g.stored) = (flags.space_uuid, seat.stored);
            let seats = &seat.placement.groups[usize::from(seat.group)].seats;
            for (_, s) in (0..).zip(seats).filter(|(i, _)| *i != seat.member) {
                let n = seat.placement.node(s.node);
                let at = resolve(&n.host).map(|ip| (ip, n.admin_port).into());
                g.unknown |= n.admin_port == 0;
                g.others.extend((n.admin_port != 0).then(|| (format!("{}:{}", n.host, n.admin_port), at)));
            }
        }
        g.others.extend(other.map(|at| (at.to_string(), Some(at))));
        g
    }
}

/// Whether what the group's other nodes say leaves it possible that this directory is the primary's.
fn judge(group: &Group, space: &[u8; 16], term: u64) -> Result<(), String> {
    let no = |why: &str| Err(format!("--adopt-role primary: {why}"));
    if group.space.is_some_and(|s| s != *space) {
        return no("this data directory holds another space than its group's");
    }
    if group.others.is_empty() {
        eprintln!(
            "adopt: WARNING: no other group member is known to ask (no --control placement naming one, no --rejoin): \
             adopting as a primary's on the operator's word alone"
        );
    }
    if group.stored {
        return no("the control plane did not answer (stored map only)");
    }
    if group.unknown {
        return no("a member of this group has no admin port in the map, so its role cannot be asked");
    }
    group.others.iter().try_for_each(|(name, at)| may_be(name, at.as_ref(), &hex(space), term))
}

fn may_be(name: &str, at: Option<&SocketAddr>, space: &str, term: u64) -> Result<(), String> {
    let no = |why: String| Err(format!("--adopt-role primary: group member {name} {why}"));
    let Some(mut p) = at.and_then(peer).filter(|p| p.said.starts_with("role=")) else {
        return no("did not answer; it may be the primary (refused until it answers)".into());
    };
    if p.space.len() != 32 || p.role.is_empty() {
        return no(format!("gave an unreadable answer: {}", p.said.chars().take(120).collect::<String>()));
    }
    if p.space != space {
        eprintln!("adopt: group member {name} holds another space ({}); not evidence either way", p.space);
        return Ok(());
    }
    // HEALTH says s of a standby that is being promoted; MOVE ROLE, with --control, says m.
    let role = at.and_then(|at| ask(at, "MOVE ROLE\n", Duration::from_millis(500)).ok()).unwrap_or_default();
    match role.strip_prefix("ROLE ").and_then(|r| r.chars().next()) {
        Some('m') => p.role = "m".into(),
        Some('p') if p.role == "s" => p.role = "p".into(),
        _ => {}
    }
    let its = p.term.parse().unwrap_or(0);
    match p.role.as_str() {
        "p" | "n" | "m" => return no(format!("is serving as primary or promoting (role {}) of this space", p.role)),
        "f" if its >= term => {
            return no(format!(
                "was this space's primary at term {its} (fenced), not older than this directory's {term}"
            ));
        }
        _ if its > term => {
            return no(format!("is at term {its}, newer than this directory's {term} (this directory is stale)"));
        }
        _ => {}
    }
    say(format_args!("adopt: group member {name} is role {} at term {its} (not newer)", p.role));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use snc_core::Greeting;

    fn at(next_lsn: u64, here: Option<u32>, standby: Option<(u32, u64, u32)>) -> Probe {
        let standby = standby.map(|(status, next_lsn, last_crc)| Greeting { status, next_lsn, last_crc });
        Probe { next_lsn, standby, here }
    }

    #[test]
    fn a_conflict_wins_then_a_standby_ahead_then_silence() {
        let good = at(9, Some(7), Some((0, 9, 7)));
        let behind = at(9, Some(7), Some((0, 5, 7)));
        let empty = at(1, None, Some((0, 1, 0)));
        let silent = at(9, None, None);
        let ahead = at(9, None, Some((0, 10, 7)));
        assert_eq!(classify(&[good, behind, empty], false), Verdict::Serve(0));
        assert_eq!(classify(&[good, silent], false), Verdict::Silent(1));
        assert_eq!(classify(&[good, silent], true), Verdict::Serve(1));
        for resume in [false, true] {
            assert_eq!(
                classify(&[silent, ahead, ahead], resume),
                Verdict::Ahead("shard 1 at LSN 9 (standby 9)".into())
            );
            for (bad, why) in [
                (at(9, None, Some((4, 10, 7))), "standby refused this primary (status 4)"),
                (at(9, Some(7), Some((0, 9, 0))), "standby's record 8 is unverified (unknown crc)"),
                (at(9, Some(7), Some((0, 9, 8))), "record 8 differs from the standby's"),
                (at(9, None, Some((0, 9, 8))), "record 8 is not here to compare"),
            ] {
                let all = [ahead, bad, silent, ahead];
                assert_eq!(classify(&all, resume), Verdict::Conflict(format!("shard 1 {why}")));
            }
        }
    }
}
