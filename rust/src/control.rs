//! The control plane's client (tools/control.h): the placement map that its members, the witnesses, hold.

use std::io;
use std::net::SocketAddrV4;
use std::time::Duration;

use crate::placement::Placement;
use crate::tls::{self, Chan};
use crate::witness::net::{ask, host_port};

const ANSWER: Duration = Duration::from_secs(2);
pub const SYNCED: Duration = Duration::from_secs(4);
const CHANGED: Duration = Duration::from_secs(5);

/// As the operator gives it: [NAME@]HOST:PORT.
pub struct Member {
    pub name: String,
    pub host: String,
    pub port: u16,
}

/// The members, each as the operator named it.
pub type Members = Vec<(String, SocketAddrV4)>;

pub enum Got {
    Map(Box<Placement>),
    /// They have none yet.
    Nothing,
    Silent(String),
}

pub fn split_name(v: &str) -> (&str, &str) {
    v.split_once('@').unwrap_or(("", v))
}

/// A list with commas between them; None: malformed.
pub fn members(list: &str) -> Option<Vec<Member>> {
    let one = |entry| {
        let (name, at) = split_name(entry);
        let (host, port) = host_port(at).filter(|_| name.is_empty() || tls::valid_name(name))?;
        Some(Member { name: name.into(), host: host.into(), port })
    };
    list.split(',').map(one).collect()
}

/// Where witnesses are. With TLS every dial then knows whose certificate each of them has.
pub fn witnesses(all: &[Member]) -> Result<Members, String> {
    for (i, m) in all.iter().enumerate().filter(|(_, m)| tls::on() && !m.name.is_empty()) {
        if all[..i].iter().any(|o| o.name == m.name) {
            return Err(format!("the member name {} is given twice", m.name));
        }
    }
    let at = |m: &Member| tls::member(&m.host, m.port, Chan::Witness, &m.name);
    all.iter().map(|m| Ok((format!("{}:{}", m.host, m.port), at(m)?))).collect()
}

/// The same for each node's admin port.
pub fn name_nodes(p: &Placement) -> Result<(), String> {
    for n in p.nodes.iter().filter(|n| tls::on() && n.admin_port != 0) {
        tls::member(&n.host, n.admin_port, Chan::Admin, &format!("node-{}", n.id))?;
    }
    Ok(())
}

/// The first answer for a majority counts: each member reads the newest map that a majority holds.
pub fn get(from: &Members) -> Got {
    let mut why = "no control member answered".to_string();
    for (name, at) in from {
        let Ok(said) = ask(*at, b"PLACEMENT GET", ANSWER) else { continue };
        let said = String::from_utf8_lossy(&said);
        if said == "NONE" {
            return Got::Nothing;
        }
        let Some(text) = said.strip_prefix("MAP ") else {
            why = format!("{name}: {said}");
            continue;
        };
        why = match Placement::decode(text).map(|p| (name_nodes(&p), p)) {
            Some((Ok(()), p)) => return Got::Map(Box::new(p)),
            Some((Err(why), _)) => why,
            None => format!("a malformed map from {name}"),
        };
    }
    Got::Silent(why)
}

pub fn ask_sync(at: SocketAddrV4) -> io::Result<Vec<u8>> {
    ask(at, b"PLACEMENT SYNC", SYNCED)
}

/// The placement after everything that was decided before this was asked, and its version.
pub fn sync(from: &Members, asks: impl Fn(SocketAddrV4) -> io::Result<Vec<u8>>) -> Result<(u64, Placement), String> {
    let mut why = "no control member answered".to_string();
    for (name, at) in from {
        let Ok(said) = asks(*at) else { continue };
        let said = String::from_utf8_lossy(&said);
        let state = said.strip_prefix("STATE ").and_then(|s| s.trim_start().split_once(' ').or(Some((s, ""))));
        let Some((version, body)) = state.and_then(|(v, body)| Some((v.parse().ok()?, body))) else {
            why = format!("{name}: {said}");
            continue;
        };
        let p = Placement::decode(body).ok_or("no placement (or a malformed one) in the control plane")?;
        return name_nodes(&p).map(|()| (version, p));
    }
    Err(why)
}

/// "OK" once `next` follows version `at`. Anything else may have happened all the same.
pub fn change(from: &Members, at: u64, next: &Placement) -> String {
    let line = format!("PLACEMENT CAS {at} {next}");
    let said = from.iter().find_map(|(_, m)| ask(*m, line.as_bytes(), CHANGED).ok());
    said.map_or("NO no control member answered".into(), |r| String::from_utf8_lossy(&r).into_owned())
}

/// "OK" once `first` is the placement.
pub fn init(from: &Members, first: &Placement) -> String {
    let line = format!("PLACEMENT INIT {first}");
    let mut last = "NO no control member answered".to_string();
    for (_, at) in from {
        let Ok(said) = ask(*at, line.as_bytes(), CHANGED) else { continue };
        last = String::from_utf8_lossy(&said).into_owned();
        if last == "OK" || last.starts_with("NO already") {
            break;
        }
    }
    last
}

/// The permanent identity of their leases, chosen when it is first asked for.
pub fn lease_authority(from: &Members) -> Option<u64> {
    from.iter().find_map(|(_, at)| {
        let said = ask(*at, b"LEASES ID", SYNCED).ok()?;
        let id = str::from_utf8(&said).ok()?.strip_prefix("ID ")?.trim();
        u64::from_str_radix(id, 16).ok().filter(|&id| id != 0)
    })
}
