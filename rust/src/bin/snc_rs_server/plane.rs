//! The control plane as a node sees it (tools/control.h): the placement map that its members hold, and the `node` and
//! `placement` files that keep this node's ID and the newest map it has seen.

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::cluster::Home;
use snc_core::placement::Placement;
use snc_core::tls::{self, Chan};
use snc_core::trace::Caller;
use snc_core::witness::net::ask;
use snc_core::{Progress, Team, put};

use crate::control::Desks;

const ANSWER: Duration = Duration::from_secs(2);
const PATIENCE: Duration = Duration::from_secs(10);
/// From one look at the map to the next.
const EVERY: Duration = Duration::from_secs(1);
const HINTED: Duration = Duration::from_millis(50);

/// The members, each as the operator named it.
pub type Members = Vec<(String, SocketAddr)>;

/// Where a node gets its map from, and what it got at the start.
pub struct Control {
    pub from: Members,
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

/// The first line of a small file; empty if there is none.
fn read(path: &Path) -> String {
    let b = fs::read(path).unwrap_or_default();
    String::from_utf8_lossy(b.split(|c| *c == b'\n').next().unwrap_or_default()).into_owned()
}

fn keep(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    put(dir, name, format!("{text}\n").as_bytes()).map_err(|_| format!("cannot write {}", dir.join(name).display()))
}

/// What `node` is in the cluster, and keeps it. Without an answer the map kept here does: what a node serves is decided by
/// what has arrived there, not by the map alone (docs/MIGRATION_FAIL_CLOSED.md).
pub fn resolve(from: &Members, dir: &Path, node: u32) -> Result<Seat, String> {
    let _caller = Caller::enter("resolve");
    let _ = fs::create_dir(dir);
    let had = read(&dir.join("node"));
    if !had.is_empty() && had != node.to_string() {
        return Err(format!("this data directory belongs to node {had}"));
    }
    let at = dir.join("placement");
    let kept = Some(read(&at)).filter(|s| !s.is_empty()).map(|s| {
        Placement::decode(&s).ok_or_else(|| format!("the stored placement map is malformed: {}", at.display()))
    });
    let kept = kept.transpose()?;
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
    if had.is_empty() {
        keep(dir, "node", &node.to_string())?;
    }
    Ok(Seat { placement, group, member, stored })
}

/// The thread that brings newer maps to the shards: no request ever waits for the control plane.
pub struct Watch {
    pub from: Members,
    pub dir: PathBuf,
    pub cluster: [u8; 16],
    pub home: Home,
    pub desks: Desks,
    pub progress: Arc<Progress>,
}

impl Watch {
    /// Until `stop` is closed.
    pub fn run(mut self, stop: Receiver<()>) {
        let _caller = Caller::enter("placement_fetch");
        let mut kept = self.home.map.epoch;
        loop {
            if let Got::Map(p) = get(&self.from)
                && p.cluster == self.cluster
            {
                // A majority's answer may be older than one this node had.
                if p.epoch > kept && keep(&self.dir, "placement", &p.to_string()).is_ok() {
                    kept = p.epoch;
                }
                self.adopt(&p);
            }
            let asked = Instant::now();
            // At once when another group has a newer one, but not all the time.
            while asked.elapsed() < if self.behind() { HINTED } else { EVERY } {
                if stop.recv_timeout(Duration::from_millis(10)) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        }
    }

    fn behind(&self) -> bool {
        self.progress.epoch_seen.load(Relaxed) > self.home.map.epoch
    }

    fn adopt(&mut self, p: &Placement) {
        let was = self.home.map.epoch;
        if p.epoch <= was {
            return;
        }
        // Only who owns what ever changes: who the groups are is as it was at the start.
        let mut map = snc_core::cluster::Map::clone(&self.home.map);
        (map.group_of, map.arrived, map.epoch) = (p.slots, p.arrived, p.epoch);
        self.home.map = Arc::new(map);
        eprintln!("snc: placement epoch {} adopted (was {was})", p.epoch);
        let map = self.home.map.clone();
        self.desks.each(move |s| s.set_map(map.clone()));
    }
}
