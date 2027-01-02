//! The control plane as a node sees it (tools/control.h): the placement map that its members hold, and the `node` and
//! `placement` files that keep this node's ID and the newest map it has seen.

use std::fs;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::cluster::Home;
use snc_core::placement::{Move, Placement};
use snc_core::tls::{self, Chan};
use snc_core::trace::Caller;
use snc_core::wal::{strerror, sync_dir};
use snc_core::witness::kept::Kept;
use snc_core::witness::net::ask;
use snc_core::{Progress, adopt_map, lock, put};

use crate::control::Desks;

const ANSWER: Duration = Duration::from_secs(2);
const SYNCED: Duration = Duration::from_secs(4);
const PATIENCE: Duration = Duration::from_secs(10);
/// From one look at the map to the next.
const EVERY: Duration = Duration::from_secs(1);
const HINTED: Duration = Duration::from_millis(50);

/// The members, each as the operator named it.
pub type Members = Vec<(String, SocketAddr)>;

/// Where a node gets its map from, and what it got at the start.
pub struct Control {
    pub from: Members,
    pub node: u32,
    pub seat: Seat,
}

/// What a node is by the map.
pub struct Seat {
    pub placement: Placement,
    pub group: u16,
    pub member: u16,
    /// Nobody answered: the map is the one kept here.
    pub stored: bool,
}

enum Got {
    Map(Box<Placement>),
    /// They have none yet.
    Nothing,
    Silent(String),
}

/// The first answer for a majority counts: each member reads the newest map that a majority holds.
fn get(from: &Members) -> Got {
    let mut why = "no control member answered".to_string();
    for (name, at) in from {
        let SocketAddr::V4(at) = at else { continue };
        let Ok(said) = ask(*at, b"PLACEMENT GET", ANSWER) else { continue };
        let said = String::from_utf8_lossy(&said);
        if said == "NONE" {
            return Got::Nothing;
        }
        let Some(text) = said.strip_prefix("MAP ") else {
            why = format!("{name}: {said}");
            continue;
        };
        why = match Placement::decode(text).map(|p| (named(&p), p)) {
            Some((Ok(()), p)) => return Got::Map(Box::new(p)),
            Some((Err(why), _)) => why,
            None => format!("a malformed map from {name}"),
        };
    }
    Got::Silent(why)
}

/// With TLS, has every dial know whose certificate each node's admin port has.
pub fn named(p: &Placement) -> Result<(), String> {
    for n in p.nodes.iter().filter(|n| tls::on() && n.admin_port != 0) {
        tls::member(&n.host, n.admin_port, Chan::Admin, &format!("node-{}", n.id))?;
    }
    Ok(())
}

/// The first line of a small file; None: there is none.
fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read(path) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(b.split(|c| *c == b'\n').next().unwrap_or_default()).into_owned())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {}", path.display(), strerror(&e))),
    }
}

pub fn keep(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    put(dir, name, format!("{text}\n").as_bytes()).map_err(|_| format!("cannot write {}", dir.join(name).display()))
}

/// Whether the directory says that it is this node's, and the map kept there.
fn kept(dir: &Path, node: u32) -> Result<(bool, Option<Placement>), String> {
    let had = read(&dir.join("node"))?;
    if let Some(had) = had.as_ref().filter(|had| **had != node.to_string()) {
        return Err(format!("this data directory belongs to node {had}"));
    }
    let at = dir.join("placement");
    let map = read(&at)?.map(|s| {
        Placement::decode(&s).ok_or_else(|| format!("the stored placement map is malformed: {}", at.display()))
    });
    Ok((had.is_some(), map.transpose()?))
}

/// What `node` is in the cluster, and keeps it, unless a server runs in the directory. Without an answer the map kept here
/// does: what a node serves is decided by what has arrived there, not by the map alone (docs/MIGRATION_FAIL_CLOSED.md).
pub fn resolve(from: &Members, dir: &Path, node: u32) -> Result<Seat, String> {
    let _caller = Caller::enter("resolve");
    if fs::create_dir(dir).is_ok() {
        sync_dir(dir.parent().unwrap_or(dir)).map_err(|e| e.to_string())?;
    }
    let _held = lock(dir).map_err(|e| crate::text(e, Some(dir)))?;
    let (named, kept) = kept(dir, node)?;
    let end = Instant::now() + PATIENCE;
    let got = loop {
        match get(from) {
            Got::Silent(_) if Instant::now() < end => sleep(Duration::from_millis(100)),
            got => break got,
        }
    };
    let (placement, stored) = match (got, kept) {
        (Got::Nothing, _) => return Err("the cluster has no placement yet (snc_ctl init)".into()),
        (Got::Silent(_), Some(p)) => (p, true),
        (Got::Silent(why), None) => return Err(why + ", and no map is stored"),
        (Got::Map(p), Some(k)) if k.cluster != p.cluster => {
            return Err("the control plane serves another cluster than the stored map's".into());
        }
        (Got::Map(p), Some(k)) if k.epoch > p.epoch => {
            return Err("the stored map is newer than the control plane's".into());
        }
        (Got::Map(p), _) => (*p, false),
    };
    let Some((group, member)) = placement.find(node) else {
        return Err(format!("node {node} is in no group of the placement map"));
    };
    if !stored {
        keep(dir, "placement", &placement.to_string())?;
    }
    if !named {
        keep(dir, "node", &node.to_string())?;
    }
    Ok(Seat { placement, group, member, stored })
}

/// Once the directory is this server's: another one may have run there since `resolve`, and kept a newer map than `epoch`.
pub fn confirm(dir: &Path, node: u32, seat: &Seat, epoch: u64) -> Result<(), String> {
    let (named, kept) = kept(dir, node)?;
    match kept {
        Some(k) if k.cluster != seat.placement.cluster || k.epoch > epoch => {
            return Err("another server kept another map in this data directory meanwhile".into());
        }
        Some(_) => {}
        None => keep(dir, "placement", &seat.placement.to_string())?, // --rejoin moved it away with the old data
    }
    if named { Ok(()) } else { keep(dir, "node", &node.to_string()) }
}

/// The map this node goes by. No request of a client ever waits for the control plane.
pub struct Plane {
    from: Members,
    kept: Vec<Kept>,
    dir: PathBuf,
    cluster: [u8; 16],
    pub group: u16,
    /// And the epoch of the last map that could not be kept.
    seen: Mutex<(Home, u64)>,
    desks: Desks,
    progress: Arc<Progress>,
}

impl Plane {
    pub fn new(
        from: Members,
        (dir, cluster): (PathBuf, [u8; 16]),
        home: Home,
        desks: Desks,
        progress: Arc<Progress>,
    ) -> Plane {
        let v4 = |(_, at): &(_, SocketAddr)| if let SocketAddr::V4(at) = at { Some(Kept::new(*at)) } else { None };
        let kept = from.iter().filter_map(v4).collect();
        Plane { from, kept, dir, cluster, group: home.group, seen: Mutex::new((home, 0)), desks, progress }
    }

    /// The thread that brings newer ones to the shards, until `stop` is closed.
    pub fn watch(&self, stop: Receiver<()>) {
        loop {
            self.refresh();
            let asked = Instant::now();
            // At once when another group has a newer one, but not all the time.
            while asked.elapsed() < if self.behind() { HINTED } else { EVERY } {
                if stop.recv_timeout(Duration::from_millis(10)) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        }
    }

    pub fn epoch(&self) -> u64 {
        self.seen.lock().unwrap().0.map.epoch
    }

    fn behind(&self) -> bool {
        self.progress.epoch_seen.load(Relaxed) > self.epoch()
    }

    /// Every shard has the newest map a member knows when this returns.
    pub fn refresh(&self) {
        let _caller = Caller::enter("placement_fetch");
        if let Got::Map(p) = get(&self.from)
            && p.cluster == self.cluster
        {
            self.adopt(&p);
        }
    }

    /// Before this standby serves: every shard has the map that is the last one decided, and this is the move that takes a
    /// slot from its group. None: nobody answered, or that map could not be kept.
    pub fn leaving(&self) -> Option<Option<Move>> {
        let p = decided(&self.from, self.cluster)?;
        self.adopt(&p);
        (self.epoch() >= p.epoch).then(|| p.leaving(self.group))
    }

    fn adopt(&self, p: &Placement) {
        let (home, failed) = &mut *self.seen.lock().unwrap();
        let was = home.map.epoch;
        // A majority's answer may be older than one this node had.
        if p.epoch <= was {
            return;
        }
        // Else a start without the control plane would go back behind what it served by.
        if let Err(why) = keep(&self.dir, "placement", &p.to_string()) {
            if *failed != p.epoch {
                *failed = p.epoch;
                eprintln!("control: {why}: placement epoch {} is not adopted", p.epoch);
            }
            return;
        }
        home.adopt(p);
        eprintln!("snc: placement epoch {} adopted (was {was})", p.epoch);
        adopt_map(&self.desks, &home.map);
    }

    pub fn sync(&self) -> Result<Placement, String> {
        sync(&self.from, one_request)
    }

    /// The same, for a request of a move: with TLS on connections that stay, here and between the members.
    pub fn sync_move(&self) -> Result<Placement, String> {
        sync(&self.from, |at| match self.kept.iter().find(|k| k.to == at) {
            Some(kept) if tls::on() => kept.ask(b"PLACEMENT SYNC MOVE", SYNCED),
            _ => one_request(at),
        })
    }
}

fn one_request(at: SocketAddrV4) -> io::Result<Vec<u8>> {
    ask(at, b"PLACEMENT SYNC", SYNCED)
}

/// The placement after everything that was decided before this was asked.
fn sync(from: &Members, asks: impl Fn(SocketAddrV4) -> io::Result<Vec<u8>>) -> Result<Placement, String> {
    let mut why = "no control member answered".to_string();
    for (name, at) in from {
        let SocketAddr::V4(at) = at else { continue };
        let Ok(said) = asks(*at) else { continue };
        let said = String::from_utf8_lossy(&said);
        let state = said.strip_prefix("STATE ").and_then(|s| s.trim_start().split_once(' ').or(Some((s, ""))));
        let Some((_, body)) = state.filter(|(version, _)| version.parse::<u64>().is_ok()) else {
            why = format!("{name}: {said}");
            continue;
        };
        let p = Placement::decode(body).ok_or("no placement (or a malformed one) in the control plane")?;
        return named(&p).map(|()| p);
    }
    Err(why)
}

/// For the start barrier, which goes by nothing older.
pub fn decided(from: &Members, cluster: [u8; 16]) -> Option<Placement> {
    let _caller = Caller::enter("placement_sync");
    let p =
        sync(from, one_request).inspect_err(|why| eprintln!("control: no linearizable placement read: {why}")).ok()?;
    if p.cluster != cluster {
        eprintln!("control: the control plane serves another cluster");
        return None;
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_gives_way_to_what_another_kept_meanwhile() {
        let map = |cluster: &str, epoch: u64| {
            let space = "1".repeat(32);
            let text = format!("v1 cluster={cluster} epoch={epoch} nodes=1@a:1 groups=1/{space}/1:2:3 slots=0*4096");
            Placement::decode(&text).unwrap()
        };
        let (ours, other) = ("a".repeat(32), "b".repeat(32));
        let dir = std::env::temp_dir().join(format!("snc-confirm-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let seat = Seat { placement: map(&ours, 2), group: 0, member: 0, stored: false };
        let kept = "another server kept another map in this data directory meanwhile";
        for (cluster, epoch, why) in [(&ours, 2, None), (&ours, 3, Some(kept)), (&other, 1, Some(kept))] {
            keep(&dir, "placement", &map(cluster, epoch).to_string()).unwrap();
            assert_eq!(confirm(&dir, 1, &seat, 2).err().as_deref(), why, "{cluster} {epoch}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
