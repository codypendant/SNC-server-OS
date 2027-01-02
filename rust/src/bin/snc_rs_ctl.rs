//! snc_ctl (tools/snc_ctl.cpp): the cluster's placement map, slot moves, and the offline commands on a stopped witness's
//! state file and a stopped node's directory. Arguments, output and exit statuses are the C++ tool's.

use std::process::exit;

use snc_core::control::{self, Got, Members, members, witnesses};
use snc_core::placement::{Node, Placement, Seat, Space};
use snc_core::tls;
use snc_core::witness::net::host_port;
use snc_core::witness::{complain, say};
use snc_core::{SLOTS, allowed_cpus, random_uuid};

#[path = "snc_rs_ctl/driver.rs"]
mod driver;
#[cfg(test)]
#[path = "../../tests/hostile/each.rs"]
mod each;
#[path = "snc_rs_ctl/offline.rs"]
mod offline;
#[cfg(test)]
#[path = "../../tests/common/rng.rs"]
mod rng;
use driver::Driver;

const USAGE: &str = "usage: snc_ctl --control HOST:PORT,... get | lease-authority
       snc_ctl --control HOST:PORT,... init --nodes ID@HOST:ADMIN,... --groups SHARDS:NODE/LINK/CLIENT+...,...
       snc_ctl --control HOST:PORT,... [--placement-v2] move [--stop-after STEP] [--chunk N] SLOT GROUP | move --abort SLOT
       snc_ctl --control HOST:PORT,... --placement-v2 placement backfill
STEP (for crash tests): prepared copying copied sealed staged committed activated
N: objects per request when copying ahead of the seal (default 8)
       snc_ctl witness-state FILE | high-water DIR
       snc_ctl refound-state IN OUT --from B --lineage L --new NEW|random --floor F --version V";

fn usage() -> ! {
    refuse(USAGE)
}

/// Nothing was asked of anyone.
fn refuse(why: &str) -> ! {
    complain(format_args!("{why}"));
    exit(2)
}

fn failed(why: &str) -> ! {
    complain(format_args!("snc_ctl: {why}"));
    exit(1)
}

fn main() {
    let args = std::env::args_os().skip(1).map(|a| a.into_string().unwrap_or_else(|_| usage()));
    let args: Vec<String> = args.collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match &words[..] {
        ["witness-state", file] => return offline::witness_state(file),
        ["high-water", dir] => return offline::high_water(dir),
        ["refound-state", from, to, flags @ ..] => return offline::refound_state(from, to, flags),
        ["witness-state" | "high-water" | "refound-state", ..] => usage(),
        _ => {}
    }
    let (mut control, mut command, mut v2) = (Vec::new(), None, false);
    let (mut nodes, mut groups, mut tls_dir, mut cluster) = ("", "", "", "");
    let mut rest = &words[..];
    while let [first, after @ ..] = rest {
        rest = after;
        match (*first, after) {
            ("--placement-v2", _) => v2 = true,
            ("placement", ["backfill", more @ ..]) => (command, rest) = (Some("backfill"), more),
            ("get" | "init" | "lease-authority", _) => command = Some(first),
            ("move", _) => {
                command = Some(first);
                break;
            }
            (flag, [value, more @ ..]) => {
                rest = more;
                match flag {
                    "--control" => control = members(value).unwrap_or_else(|| usage()),
                    "--tls-dir" => tls_dir = value,
                    "--cluster-name" => cluster = value,
                    "--nodes" => nodes = value,
                    "--groups" => groups = value,
                    _ => usage(),
                }
            }
            _ => usage(),
        }
    }
    let Some(command) = command.filter(|_| !control.is_empty() && tls_dir.is_empty() == cluster.is_empty()) else {
        usage()
    };
    if !tls_dir.is_empty() {
        tls::init(tls_dir.as_ref(), cluster, tls::OPERATOR, allowed_cpus().unwrap_or_default())
            .unwrap_or_else(|why| refuse(&format!("snc_ctl: TLS: {why}")));
    }
    let from = witnesses(&control).unwrap_or_else(|why| refuse(&format!("snc_ctl: --control {why}")));
    match command {
        "get" => match control::get(&from) {
            Got::Map(p) => say(format_args!("{p}")),
            Got::Nothing => say(format_args!("none")),
            Got::Silent(why) => failed(&why),
        },
        "lease-authority" => match control::lease_authority(&from) {
            Some(id) => say(format_args!("{id:016x}")),
            None => failed("no lease authority answered"),
        },
        "init" => init(&from, nodes, groups, v2),
        "backfill" if !v2 => {
            refuse("snc_ctl: backfill writes placement v2: pass --placement-v2 once every node reads v2")
        }
        "backfill" => {
            let said = Driver::new(from, v2).backfill();
            say(format_args!("{said}"));
            exit(i32::from(!said.starts_with("BACKFILLED") && !said.starts_with("NOTHING")))
        }
        _ => one_move(Driver::new(from, v2), rest),
    }
}

/// Plain digits: no sign, no space.
fn number(v: &str, most: u64) -> Option<u64> {
    let digits = (1..=20).contains(&v.len()) && v.bytes().all(|c| c.is_ascii_digit());
    v.parse().ok().filter(|&n| digits && n <= most)
}

fn one_move(mut d: Driver, mut args: &[&str]) {
    while let [flag @ ("--stop-after" | "--chunk"), value, rest @ ..] = args
        && rest.len() >= 2
    {
        if *flag == "--chunk" {
            let Some(n) = number(value, i32::MAX as u64) else { usage() };
            d.chunk = n.max(1) as usize;
        } else {
            d.stop_after = Some(value.to_string());
        }
        args = rest;
    }
    let slot = |v| number(v, SLOTS as u64 - 1).map(|n| n as u16);
    let said = match args {
        ["--abort", of] => slot(of).map(|of| d.abort(of)),
        [of, to] => slot(of).zip(number(to, u16::MAX.into())).map(|(of, to)| d.run(of, to as u16)),
        _ => None,
    };
    let said = said.unwrap_or_else(|| usage());
    say(format_args!("{said}"));
    let over = said == "DONE" || said == "NONE" || said.starts_with("ABORTED") || said.starts_with("STOPPED");
    exit(i32::from(!over || said.contains("E_LINEAGE")))
}

fn init(from: &Members, nodes: &str, groups: &str, v2: bool) {
    if [nodes, groups].iter().any(|l| l.is_empty() || l.ends_with(',')) {
        refuse("snc_ctl: --nodes and --groups take a list with no trailing comma");
    }
    let bad = |what: &str, v: &str, form: &str| -> ! { refuse(&format!("snc_ctl: bad {what} '{v}' ({form})")) };
    let node = |v: &str| {
        let (id, at) = v.split_once('@')?;
        let (host, admin_port) = host_port(at)?;
        Some(Node { id: number(id, u32::MAX.into())? as u32, host: host.into(), admin_port })
    };
    let seat = |v: &str| {
        let [node, link, client] = v.split('/').collect::<Vec<_>>()[..] else { return None };
        let port = |v| number(v, 0xffff).map(|n| n as u16);
        Some(Seat { node: number(node, u32::MAX.into())? as u32, link_port: port(link)?, client_port: port(client)? })
    };
    let uuid = || random_uuid().unwrap_or_else(|e| failed(&format!("cannot read random bytes: {e}")));
    let group = |v: &str| {
        let (shards, seats) = v.split_once(':').filter(|_| !v.ends_with('+'))?;
        let shards = number(shards, 0xffff)? as u16;
        let all = seats.split('+').filter(|_| !seats.is_empty());
        let seats = all.map(|s| seat(s).unwrap_or_else(|| bad("member", s, "NODE/LINK/CLIENT"))).collect();
        Some(Space { shards, uuid: uuid(), seats })
    };
    let all = nodes.split(',').map(|v| node(v).unwrap_or_else(|| bad("node", v, "ID@HOST:ADMIN"))).collect();
    let form = "SHARDS:NODE/LINK/CLIENT+...";
    let groups = groups.split(',').map(|v| group(v).unwrap_or_else(|| bad("group", v, form))).collect();
    let first = Placement::initial(uuid(), all, groups).unwrap_or_else(|why| refuse(&format!("snc_ctl: {why}")));
    let first = Placement { v2, ..first };
    let said = control::init(from, &first);
    if said == "OK" {
        return say(format_args!("{first}"));
    }
    say(format_args!("{said}"));
    exit(1)
}
