//! The Rust witness: `snc_witness`'s command line, port, state file and exit statuses. It serves the
//! cluster's placement map and mint lease blocks; flags for what it does not do yet are refused by name.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use snc_core::witness::net::{host_port, is_this_machine, resolve};
use snc_core::witness::paxos::{Node, create_state};
use snc_core::witness::serve::Witness;

const USAGE: &str =
    "usage: snc_rs_witness --port P --state FILE [--id I --peers H:P,...] [--new-state 1] [--host ADDR]";

fn refuse(why: impl AsRef<str>) -> ! {
    eprintln!("{}", why.as_ref());
    exit(2)
}

struct Args {
    port: u16,
    host: Ipv4Addr,
    id: usize,
    peers: Option<String>,
    state: PathBuf,
    new_state: bool,
    debug: bool,
    clock_offset_ms: i64,
}

fn main() {
    // A thread that dies holding the state's lock would leave a witness that answers nothing.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        report(p);
        std::process::abort();
    }));
    let a = parse(
        std::env::args_os()
            .skip(1)
            .map(|v| v.into_string().unwrap_or_else(|v| refuse(format!("bad argument {}", v.display())))),
    );
    let (peers, id) = match &a.peers {
        Some(list) => (check_peers(&a, list), a.id),
        // Alone it dials itself at 127.0.0.1.
        None if a.host == Ipv4Addr::LOCALHOST => (vec![SocketAddrV4::new(a.host, a.port)], 0),
        None => refuse(format!(
            "snc_witness: --host {0} without --peers: alone it would dial itself at 127.0.0.1:{1} and never reach \
             its own quorum. Pass --peers naming this witness at {0}:{1}",
            a.host, a.port
        )),
    };
    check_state(&a.state, a.new_state);
    if a.new_state {
        create_state(&a.state);
    }
    let n = peers.len();
    let paxos = Node::open(a.state.clone(), peers, id, "ha/0").unwrap_or_else(|why| {
        refuse(format!("paxos: state file {}: {why}; not starting (docs/PAXOS_BALLOTS.md 9)", a.state.display()))
    });
    paxos.debug.clock_offset_ms.store(a.clock_offset_ms, Relaxed);
    let listener = TcpListener::bind((a.host, a.port)).unwrap_or_else(|e| {
        eprintln!("snc_witness: cannot listen on {}:{}: {e}", a.host, a.port);
        exit(1)
    });
    // Unlike println!, a closed stdout is no reason to stop.
    let _ = write!(
        std::io::stdout(),
        "snc_witness: port {}, {n} witness{}\nsnc_witness: listening on {}, loopback only (--host)\n\
         snc_witness: no pair to watch: placement and leases only\n",
        a.port,
        if n == 1 { "" } else { "es" },
        a.host
    );
    Arc::new(Witness { paxos, debug: a.debug }).serve(listener)
}

fn parse(mut args: impl Iterator<Item = String>) -> Args {
    let (mut port, mut state, mut host) = (0u16, None, "127.0.0.1".to_string());
    let (mut id, mut peers, mut new_state, mut debug, mut clock_offset_ms) = (0usize, None, false, false, 0i64);
    while let Some(k) = args.next() {
        let v = args.next().unwrap_or_else(|| refuse(format!("missing value for {k}")));
        let bad = format!("bad flag {k} {v}");
        match k.as_str() {
            "--port" => port = v.parse().unwrap_or_else(|_| refuse(&bad)),
            "--host" => host = v,
            "--state" => state = Some(PathBuf::from(v)),
            "--id" => id = v.parse().unwrap_or_else(|_| refuse(&bad)),
            "--peers" if v.is_empty() => refuse("bad peer list '' (empty; leave --peers out for a lone witness)"),
            "--peers" => peers = Some(v),
            "--new-state" if v == "0" || v == "1" => new_state = v == "1",
            "--debug" => debug = v == "1",
            "--debug-clock-offset-ms" => clock_offset_ms = v.parse().unwrap_or_else(|_| refuse(&bad)),
            "--tls-dir" | "--cluster-name" | "--primary" | "--standby" | "--group" | "--failover-ms" | "--poll-ms"
            | "--health-verb" => refuse(format!("snc_rs_witness: {k} is not built yet: use snc_witness")),
            _ => refuse(&bad),
        }
    }
    let Some(state) = state.filter(|s| port != 0 && !s.as_os_str().is_empty()) else { refuse(USAGE) };
    let host: Ipv4Addr = host.parse().unwrap_or_else(|_| {
        refuse(format!("snc_witness: --host {host} is not an IPv4 address (0.0.0.0 is every interface)"))
    });
    if clock_offset_ms != 0 && !debug {
        refuse("--debug-clock-offset-ms needs --debug 1 (tests only)");
    }
    if !host.is_loopback() {
        refuse(format!(
            "snc_witness: --host {host} is not loopback: without --tls-dir every channel is loopback only \
             (docs/PORT_AUTHENTICATION_DESIGN.md 5.1)"
        ));
    }
    Args { port, host, id, peers, state, new_state, debug, clock_offset_ms }
}

/// One acceptor, one place in the quorum (docs/PAXOS_BALLOTS.md 9): every entry names a distinct endpoint,
/// and this witness's own entry is where it listens. Not detectable here: one remote host named by two of
/// its addresses.
fn check_peers(a: &Args, list: &str) -> Vec<SocketAddrV4> {
    if list.ends_with(',') {
        refuse(format!("bad peer list {list} (trailing comma)"));
    }
    let mut names = Vec::new();
    let mut peers = Vec::new();
    for entry in list.split(',') {
        let (name, at) = entry.split_once('@').unwrap_or(("", entry));
        let named = name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._".contains(&b));
        let Some((host, port)) = host_port(at).filter(|_| named && name.len() <= 63) else {
            refuse(format!("bad peer {at}"))
        };
        if !name.is_empty() && names.contains(&name) {
            refuse(format!("snc_witness: --peers names {name} twice: one witness would count twice"));
        }
        names.push(name);
        peers.push((host, port));
    }
    if peers.len() > 63 || peers.get(a.id).is_none_or(|p| p.1 != a.port) {
        refuse(format!("--id must index this witness (port {}) in --peers", a.port));
    }
    let mut at = Vec::<SocketAddrV4>::new();
    for &(host, port) in &peers {
        let ip = resolve(host).unwrap_or_else(|| refuse(format!("peer {host}:{port}: cannot resolve its host")));
        // Every address of this machine may reach one listener, so its entries differ by port alone.
        let local = is_this_machine(ip);
        if let Some(j) =
            at.iter().position(|q| q.port() == port && (*q.ip() == ip || local && is_this_machine(*q.ip())))
        {
            let what = if local { "this machine".to_string() } else { ip.to_string() };
            refuse(format!(
                "--peers names {what}:{port} twice (entries {j} and {}): one witness would count twice toward a \
                 majority",
                at.len()
            ));
        }
        at.push(SocketAddrV4::new(ip, port));
    }
    let own = *at[a.id].ip();
    if !is_this_machine(own) {
        refuse(format!("--id {} names {}, which is not an address of this machine", a.id, at[a.id]));
    }
    if own.is_loopback()
        && let Some(i) = at.iter().position(|p| !is_this_machine(*p.ip()))
    {
        refuse(format!(
            "snc_witness: --peers names this witness (--id {}) at {}, but peer {} is on another machine and could \
             not reach it there: name this machine's address in --peers and pass it as --host \
             (docs/LISTENER_EXPOSURE.md)",
            a.id, peers[a.id].0, peers[i].0
        ));
    }
    if own != a.host {
        refuse(format!(
            "snc_witness: --peers names this witness (--id {}) at {}, but it would listen on {} only: the other \
             witnesses could not reach it. Pass --host {own} (or --host 0.0.0.0); nothing on the witness port \
             authenticates its peer (docs/LISTENER_EXPOSURE.md)",
            a.id, peers[a.id].0, a.host
        ));
    }
    if let Some(p) = at.iter().find(|p| !p.ip().is_loopback()) {
        refuse(format!("snc_witness: peer {p} is not loopback: without --tls-dir every channel is loopback only"));
    }
    at
}

/// The state file is created only on a witness's first start and never again: one that answered Paxos
/// requests and lost its state must not come back as itself (docs/PAXOS_BALLOTS.md 6 and 9).
fn check_state(path: &Path, new_state: bool) {
    let at = path.display();
    let exists = match std::fs::metadata(path) {
        Ok(m) if !m.is_file() => refuse(format!("snc_witness: state file {at} is not a regular file")),
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => refuse(format!("snc_witness: state file {at}: {e}")),
    };
    if exists && new_state {
        refuse(format!(
            "snc_witness: --new-state 1 but {at} exists: refusing to replace a witness's state (a witness that \
             lost its state must not rejoin as itself)"
        ));
    }
    if !exists && !new_state {
        refuse(format!(
            "snc_witness: state file {at} does not exist. A witness's first start says so with --new-state 1; a \
             witness that ran before and lost its state must not be restarted as itself (docs/PAXOS_BALLOTS.md)"
        ));
    }
}
