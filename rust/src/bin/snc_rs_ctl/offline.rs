//! On what a stopped process left (docs/AFR_AUTHORITY_REFOUND.md 4): a witness's state file, a node's data directory.

use std::fs::{self, File};
use std::path::Path;
use std::process::exit;

use snc_core::lease::FIRST_BLOCK_LEASE;
use snc_core::placement::hex;
use snc_core::tls::sha256;
use snc_core::wal::strerror;
use snc_core::witness::paxos::{Acceptor, Offline, Value};
use snc_core::witness::say;
use snc_core::witness::serve::{LEASE_LIMIT, MAX_BLOCK};
use snc_core::{OpenError, high_water as leases_seen, lock, random_u64, read_authority, read_superblock};

use crate::{failed, number, refuse, usage};

/// The witness's own rules: any line that it cannot read ends this.
fn state(path: &str) -> (Offline, Acceptor) {
    if let Err(e) = fs::metadata(path) {
        failed(&format!("{path}: {}", strerror(&e)));
    }
    let all = Offline::read(Path::new(path), "ha/0").unwrap_or_else(|why| {
        refuse(&format!("paxos: state file {path}: {why}; not starting (docs/PAXOS_BALLOTS.md 9)"))
    });
    let leases = all.acceptor(b"leases");
    (all, leases)
}

fn hex_id(v: &str) -> Option<u64> {
    let digits = (1..=16).contains(&v.len()) && v.bytes().all(|c| c.is_ascii_hexdigit());
    u64::from_str_radix(v, 16).ok().filter(|_| digits)
}

/// The next lease and the authority's ID (0: from before it had one). None: not as a witness writes it, and nothing of it
/// is used.
fn leases(v: &Value) -> Option<(u64, u64)> {
    let text = str::from_utf8(&v.body).ok()?;
    let (next, id) = match text.split_ascii_whitespace().collect::<Vec<_>>()[..] {
        [] => return Some((FIRST_BLOCK_LEASE, 0)),
        ["next", next, "by", _] => (next, 0),
        ["next", next, "id", id, "by", _] if id.len() == 16 => (next, hex_id(id)?),
        _ => return None,
    };
    Some((number(next, LEASE_LIMIT)?, id))
}

fn unread(which: &str, v: &Value) -> String {
    format!("cannot read the {which} leases value: {}", String::from_utf8_lossy(&v.body))
}

fn hash_of(path: &str) -> String {
    let bytes = fs::read(path).unwrap_or_else(|e| failed(&format!("{path}: {}", strerror(&e))));
    hex(&sha256(&bytes))
}

pub fn witness_state(path: &str) {
    let (_, a) = state(path);
    let (next, id) = leases(&a.chosen).unwrap_or_else(|| failed(&unread("chosen", &a.chosen)));
    let accepted = (a.ballot != 0).then(|| {
        let (next, _) = leases(&a.accepted).unwrap_or_else(|| failed(&unread("accepted", &a.accepted)));
        (a.accepted.version.to_string(), next.to_string())
    });
    let (version, accepted_next) = accepted.unwrap_or(("-".into(), "-".into()));
    say(format_args!(
        "leases chosen_version={} next={next} id={id:016x} accepted_version={version} accepted_next={accepted_next} \
         open={} sha256={}",
        a.chosen.version,
        a.open,
        hash_of(path)
    ));
}

pub fn high_water(at: &str) {
    let dir = Path::new(at);
    if !File::open(dir).and_then(|d| d.metadata()).is_ok_and(|m| m.is_dir()) {
        failed(&format!("cannot open {at}"));
    }
    let why = |e| match e {
        OpenError::InUse => format!("{at} is in use by a running engine (its lock is held): stop it first"),
        OpenError::Io(e) => format!("{at}: {}", strerror(&e)),
        OpenError::Storage(m) | OpenError::Corrupt(m) | OpenError::Unsupported(m) => {
            if m.contains(at) {
                m
            } else {
                format!("{m} in {at}")
            }
        }
        e => format!("{at}: {e:?}"),
    };
    let _held = lock(dir).unwrap_or_else(|e| failed(&why(e)));
    let Some(sb) = read_superblock(dir).unwrap_or_else(|e| failed(&why(e))) else {
        failed(&format!("no valid superblock in {at}"))
    };
    let Ok(file) = read_authority(dir) else { failed(&format!("the lease_authority file in {at} is damaged")) };
    let seen = leases_seen(dir, &sb).unwrap_or_else(|e| failed(&why(e)));
    say(format_args!(
        "authority superblock={:016x} file={} lease_lo={} lease_hi={} next_lease={} high_water={seen}",
        sb.lease_authority,
        file.map_or("missing".into(), |id| format!("{id:016x}")),
        sb.lease_lo,
        sb.lease_hi,
        sb.next_lease
    ));
}

pub fn refound_state(from: &str, to: &str, flags: &[&str]) {
    let (mut old, mut lineage, mut new, mut floor, mut version) = (None, None, None, None, None);
    for pair in flags.chunks(2) {
        let &[flag, v] = pair else { usage() };
        let (to, value) = match (flag, v) {
            ("--from", _) => (&mut old, hex_id(v)),
            ("--lineage", _) => (&mut lineage, hex_id(v)),
            ("--new", "random") => (&mut new, Some(random_u64() | 1)),
            ("--new", _) => (&mut new, hex_id(v)),
            ("--floor", _) => (&mut floor, number(v, u64::MAX)),
            ("--version", _) => (&mut version, number(v, u64::MAX)),
            _ => usage(),
        };
        if value.is_none() || to.is_some() {
            usage();
        }
        *to = value;
    }
    let (Some(old), Some(lineage), Some(new), Some(floor), Some(version)) = (old, lineage, new, floor, version) else {
        usage()
    };
    let no = |why: String| -> ! { failed(&format!("refound refused: {why}")) };
    if fs::metadata(to).is_ok() {
        no(format!("{to} exists"));
    }
    let (all, a) = state(from);
    let (next, id) = leases(&a.chosen).unwrap_or_else(|| no(unread("chosen", &a.chosen)));
    let top = a.chosen.version.max(a.open).max(a.accepted.version);
    let refused = match () {
        _ if lineage == 0 => Some("--lineage is 0".into()),
        _ if id != old => Some(format!("the leases ID in {from} is {id:016x}, not --from {old:016x}")),
        _ if old != lineage && old != 0 => {
            Some("--from must be --lineage, or 0 for a backup from before the authority's ID".into())
        }
        _ if new == 0 || new == lineage => Some("--new must be nonzero and differ from --lineage".into()),
        _ if floor < FIRST_BLOCK_LEASE => Some("--floor is below 2^32".into()),
        _ if version <= top => Some(format!("--version must be above {top} (leases chosen, open, accepted)")),
        _ if version >= 1 << 63 => Some("--version must be below 2^63 (room for the instances after it)".into()),
        _ => None,
    };
    if let Some(why) = refused {
        no(why);
    }
    if a.ballot != 0 {
        let (next, _) = leases(&a.accepted).unwrap_or_else(|| no(unread("accepted", &a.accepted)));
        if next > floor {
            no(format!("--floor is below the accepted value's next {next}"));
        }
    }
    let start = next.max(floor);
    if start > LEASE_LIMIT - MAX_BLOCK {
        no("lease space exhausted".into());
    }
    let chosen = Value { version, body: format!("next {start} id {new:016x} by refound").into_bytes() };
    all.write_reset(b"leases", chosen.clone(), Path::new(to));
    if state(to).1 != (Acceptor { chosen, open: version + 1, ..Acceptor::default() }) {
        no(format!("{to} does not read back as written"));
    }
    say(format_args!(
        "refound from={old:016x} lineage={lineage:016x} new={new:016x} floor={floor} version={version} next={start} \
         sha256={}",
        hash_of(to)
    ));
    exit(0)
}
