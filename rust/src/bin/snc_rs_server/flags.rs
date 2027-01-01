//! snc_server's command line (tools/snc_server.cpp main). What is built is checked with C++'s messages and exit
//! status 2; a flag, default or SNC_ variable for something not built is refused by name with status NOT_BUILT.

use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs};
use std::path::PathBuf;
use std::process::exit;
use std::sync::Arc;
use std::time::Duration;

use snc_core::cluster::{self, Home, Map};
use snc_core::lease::FIRST_BLOCK_LEASE;
use snc_core::tls::{self, Chan};
use snc_core::wal::MAX_SHARDS;
use snc_core::witness::net::{is_this_machine, resolve};
use snc_core::xnode::Times;
use snc_core::{Admission, CkptConfig, Halt, Intake, Limits, LinkConfig, LinksFrom, Rebind, Replica, allowed_cpus};

use crate::audit::AuditDir;
use crate::plane::{self, Control, Members};

/// No snc_server exit status, so a missing capability never passes for one of its refusals.
pub const NOT_BUILT: i32 = 3;

/// Every other snc_server flag: whether it takes a value, and what has to be built first.
#[rustfmt::skip]
const WAITING: &[(&str, bool, &str)] = &[
    ("--pages", true, "huge pages"),
    ("--report-ms", true, "reports"),
];

const WALK_US_MAX: u64 = 60_000_000;

/// The environment snc_server reads outside debug mode.
const WAITING_ENV: &[(&str, &str)] = &[("SNC_HA_KEEP", "kept witness connections")];

pub struct Flags {
    pub shards: u16,
    pub host: Ipv4Addr,
    /// None: with TLS no client port is opened that was not asked for.
    pub port: Option<u16>,
    /// 0: no admin port.
    pub admin_port: u32,
    /// None: in memory.
    pub data_dir: Option<PathBuf>,
    /// Where AUDIT NAME writes.
    pub audit_dir: Option<AuditDir>,
    /// Whether the admin port takes the DEBUG verbs.
    pub debug_admin: bool,
    pub halt: Option<Halt>,
    /// Whether the admin port keeps a connection that asks for it.
    pub keep: bool,
    pub mint_local: bool,
    pub placement_unchecked: bool,
    pub io_fence_adopt: bool,
    pub space_uuid: Option<[u8; 16]>,
    /// Where a standby listens for its primary: shard s on the port plus s.
    pub standby: Option<u16>,
    pub standby_host: Ipv4Addr,
    pub standby_host_given: bool,
    /// Its standby, with --replica-of. The CPUs are to be filled in.
    pub replica: Option<Replica>,
    /// Where it sends its checkpoint from; 0: nowhere.
    pub seed_port: u16,
    /// HOST:PORT that an empty directory is seeded from.
    pub seed_from: Option<String>,
    /// How long each leave to serve reads is that a standby asks for; 0: it serves none.
    pub standby_reads: Duration,
    /// One CPU per shard, reused when there are more shards. Empty or negative: the allowed CPUs in turn.
    pub cpus: Vec<i64>,
    /// How long a record waits for others before its flush.
    pub group_commit: Duration,
    /// Never sleep.
    pub spin: bool,
    /// The time from one checkpoint to the next. None: none are taken.
    pub checkpoint: Option<Duration>,
    /// 0: sessions are kept for good.
    pub session_ttl_s: u32,
    pub ckpt: CkptConfig,
    pub admission: Admission,
    pub move_turns: Limits,
    /// Whether a stage is done in such turns, or in one.
    pub move_units: bool,
    pub intake: Intake,
    /// How many requests a shard may have at other shards.
    pub pending_budget: u64,
    pub witnesses: Vec<SocketAddr>,
    /// Where the witnesses dial this node's admin port. Empty: where it listens.
    pub admin_endpoint: String,
    /// Else the witnesses.
    pub leases: Vec<SocketAddr>,
    pub lease_authority: u64,
    pub rebind: Option<Rebind>,
    pub rejoin: Option<Rejoin>,
    /// The term that an operator lets this node serve alone.
    pub resume: Option<u64>,
    pub adopt: Option<Role>,
    /// What it is in a cluster.
    pub home: Option<Home>,
    /// What said so, if not --cluster.
    pub control: Option<Control>,
    pub links: LinksFrom,
    pub xnode: LinkConfig,
}

/// The other node of the pair, which may have become the primary.
pub struct Rejoin {
    /// Where this one then listens for it.
    pub port: u16,
    pub admin: SocketAddr,
    /// HOST:PORT that it sends its checkpoint from.
    pub seed: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Primary,
    Standby,
}

fn refuse(why: &str) -> ! {
    eprintln!("{why}");
    exit(2)
}

fn not_built(what: &str, needs: &str) -> ! {
    eprintln!("snc_rs_server: {what} is not built yet: needs {needs}");
    exit(NOT_BUILT)
}

pub fn parse(args: impl Iterator<Item = OsString>) -> Flags {
    let mut host = "127.0.0.1".to_string();
    let mut f = Flags {
        shards: 0,
        host: Ipv4Addr::LOCALHOST,
        port: None,
        admin_port: 0,
        data_dir: None,
        audit_dir: None,
        debug_admin: false,
        halt: None,
        keep: true,
        mint_local: true,
        placement_unchecked: false,
        io_fence_adopt: false,
        space_uuid: None,
        standby: None,
        standby_host: Ipv4Addr::LOCALHOST,
        standby_host_given: false,
        replica: None,
        seed_port: 0,
        seed_from: None,
        standby_reads: Duration::ZERO,
        cpus: Vec::new(),
        group_commit: Duration::from_micros(50),
        spin: false,
        checkpoint: None,
        session_ttl_s: 3600,
        ckpt: CkptConfig::default(),
        admission: Admission::default(),
        move_turns: Limits { time: Duration::from_millis(1), bytes: 1 << 20, window: 8 << 20 },
        move_units: true,
        intake: Intake::default(),
        pending_budget: 131_072,
        witnesses: Vec::new(),
        admin_endpoint: String::new(),
        leases: Vec::new(),
        lease_authority: 0,
        rebind: None,
        rejoin: None,
        resume: None,
        adopt: None,
        home: None,
        control: None,
        links: LinksFrom::default(),
        xnode: LinkConfig::default(),
    };
    let mut shards = 0;
    let mut standby_host = None;
    let mut replica = Replica {
        host: String::new(),
        name: String::new(),
        port: 0,
        sync: true,
        timeout: Duration::from_millis(2000),
        witnessed: false,
        retain: 1 << 30,
        catchup: 0,
        cpus: Vec::new(),
    };
    let mut accept_loss = false;
    let (mut witnesses, mut leases, mut control) = (Vec::new(), Vec::new(), Vec::new());
    let (mut groups, mut group, mut member, mut node_id) = (Vec::new(), 0, 0, -1);
    let (mut hb, mut dead, mut release, mut block) = (100, 1000, 3000, 2000);
    let (mut tls_dir, mut cluster_name, mut peers) = (String::new(), String::new(), None);
    let mut waiting = None;
    let mut audit_dir = PathBuf::new();
    let mut args = args;
    while let Some(k) = args.next() {
        let k = k.to_string_lossy().into_owned();
        let mut raw = || args.next().unwrap_or_else(|| refuse(&format!("missing value for {k}")));
        let mut val = || raw().to_string_lossy().into_owned();
        match k.as_str() {
            "--shards" => {
                shards = leading_number(&val());
                if !(0..=i64::from(MAX_SHARDS)).contains(&shards) {
                    refuse(&format!("--shards takes 1 to {MAX_SHARDS}"));
                }
            }
            "--cpus" => f.cpus = val().split_terminator(',').map(leading_number).collect(),
            "--session-ttl-s" => f.session_ttl_s = leading_number(&val()) as u32,
            "--group-commit-us" => f.group_commit = Duration::from_micros((leading_number(&val()) as u32).into()),
            "--checkpoint-s" => {
                let s = leading_float(&val());
                f.checkpoint = (s > 0.0).then(|| Duration::try_from_secs_f64(s).unwrap_or(Duration::MAX));
            }
            "--ckpt-pacing" => match val().as_str() {
                v @ ("on" | "off") => f.ckpt.pacing = v == "on",
                _ => refuse("--ckpt-pacing takes on or off"),
            },
            "--ckpt-target-ms" | "--ckpt-max-age-ms" => {
                let ms = number(&val()).filter(|&n| n <= 1 << 40);
                let ns = 1_000_000 * ms.unwrap_or_else(|| refuse(&format!("{k} takes a number of milliseconds")));
                *(if k == "--ckpt-target-ms" { &mut f.ckpt.pacer.target } else { &mut f.ckpt.pacer.max_age }) = ns;
            }
            "--ckpt-walk-batch" => {
                let n = number(&val()).and_then(|n| u32::try_from(n).ok()).filter(|&n| n != 0);
                f.ckpt.batch = n.unwrap_or_else(|| refuse(&format!("{k} takes 1 to {}", u32::MAX)));
            }
            "--ckpt-walk-min-us" | "--ckpt-walk-max-us" | "--ckpt-walk-ceiling-us" | "--ckpt-walk-step-us" => {
                let us = number(&val()).filter(|n| (1..=WALK_US_MAX).contains(n));
                let ns = 1000 * us.unwrap_or_else(|| refuse(&format!("{k} takes 1 to {WALK_US_MAX} microseconds")));
                let p = &mut f.ckpt.pacer;
                *match k.as_str() {
                    "--ckpt-walk-min-us" => &mut p.walk_min,
                    "--ckpt-walk-max-us" => &mut p.walk_max,
                    "--ckpt-walk-ceiling-us" => &mut p.walk_ceiling,
                    _ => &mut p.walk_step,
                } = ns;
            }
            "--ckpt-io" => ckpt_io(&val(), "--ckpt-io").unwrap_or_else(|| refuse("--ckpt-io takes legacy or dsync")),
            "--ckpt-window" => {
                let n = number(&val()).filter(|n| (1..=64).contains(n));
                f.ckpt.window = n.unwrap_or_else(|| refuse("--ckpt-window takes 1 to 64")) as u32;
            }
            "--ckpt-sync-tokens" => {
                let n = number(&val()).filter(|&n| n <= 256);
                f.ckpt.sync_tokens =
                    n.unwrap_or_else(|| refuse("--ckpt-sync-tokens takes 0 (unlimited) to 256")) as u32;
            }
            "--spin" => f.spin = true,
            "--admission" => match val().as_str() {
                "s1" => {}
                "legacy" => {
                    eprintln!("snc_rs_server: --admission legacy is not offered, only s1");
                    exit(NOT_BUILT)
                }
                _ => refuse("--admission takes s1 or legacy"),
            },
            "--move-units" => match val().as_str() {
                "on" => f.move_units = true,
                "off" => f.move_units = false,
                _ => refuse("--move-units takes on or off"),
            },
            "--move-unit-us" => match positive(&k, &val()) {
                us if us <= 10_000_000 => f.move_turns.time = Duration::from_micros(us),
                _ => refuse("--move-unit-us takes a positive number"),
            },
            "--move-unit-bytes" => f.move_turns.bytes = positive(&k, &val()),
            "--move-window-bytes" => f.move_turns.window = positive(&k, &val()),
            "--wal-buffer-budget-bytes" => f.admission.wal_buffer_bytes = positive(&k, &val()),
            "--waiter-budget-bytes" => f.admission.waiter_bytes = positive(&k, &val()),
            "--pending-budget" => f.pending_budget = positive(&k, &val()),
            "--host" => host = val(),
            "--port" => f.port = Some(leading_number(&val()) as u16),
            "--admin-port" => f.admin_port = leading_number(&val()) as u32,
            "--data-dir" => f.data_dir = Some(raw().into()).filter(|d: &PathBuf| !d.as_os_str().is_empty()),
            "--audit-dir" => audit_dir = raw().into(),
            "--debug-admin" => f.debug_admin = true,
            "--debug-barrier" => match val() {
                v if v == "crash" => f.halt = Some(Halt::Crash),
                v => match v.strip_prefix("hold:").map(leading_number) {
                    Some(0) => {}
                    Some(ms) => f.halt = Some(Halt::Hold(Duration::from_millis(ms as u32 as u64))),
                    None => refuse("--debug-barrier takes hold:MS or crash"),
                },
            },
            // Only sizes C++'s tables in advance.
            "--objects" => drop(val()),
            "--no-mint-local" => f.mint_local = false,
            "--no-keep" => f.keep = false,
            "--io-fence-adopt" => f.io_fence_adopt = true,
            "--sb-placement" => {
                if val() != "unchecked" {
                    refuse("--sb-placement takes unchecked");
                }
                f.placement_unchecked = true;
            }
            "--space-uuid" => {
                let given = uuid(&val());
                f.space_uuid = Some(given.unwrap_or_else(|| refuse("--space-uuid takes 32 hex digits, not all zero")));
            }
            "--standby" => f.standby = Some(leading_number(&val()) as u16),
            "--standby-host" => standby_host = Some(val()),
            "--seed-port" => f.seed_port = leading_number(&val()) as u16,
            "--tls-dir" => tls_dir = val(),
            "--cluster-name" => cluster_name = val(),
            "--versions" => {
                println!("{}", tls::LIBRARY);
                exit(0)
            }
            "--seed-from" => f.seed_from = Some(val()).filter(|a| !named(a).1.is_empty()),
            "--replica-of" => {
                let v = val();
                let (name, at) = named(&v);
                replica.name = name.into();
                let (host, port) = at
                    .rsplit_once(':')
                    .filter(|(host, _)| !host.is_empty())
                    .unwrap_or_else(|| refuse("--replica-of takes [NAME@]HOST:PORT"));
                (replica.host, replica.port) = (host.into(), leading_number(port) as u16);
            }
            "--async-replica" => replica.sync = false,
            "--accept-acked-write-loss" => accept_loss = true,
            "--replica-timeout-ms" => {
                replica.timeout = Duration::from_millis((leading_number(&val()) as u32).into());
            }
            "--standby-reads" => f.standby_reads = Duration::from_millis((leading_number(&val()) as u32).into()),
            "--replica-retain-mib" => replica.retain = (leading_number(&val()) as u64) << 20,
            "--catchup-mib-s" => replica.catchup = (leading_float(&val()) * f64::from(1 << 20)) as u64,
            "--cluster" => {
                let all = cluster::parse(&val());
                groups = all.unwrap_or_else(|why| refuse(&format!("snc_server: --cluster refused: {why}")));
            }
            "--group" => group = leading_number(&val()) as u16,
            "--member" => member = leading_number(&val()) as u16,
            "--node-id" => node_id = leading_number(&val()),
            "--links-generation-file" => {
                f.links.file = Some(raw().into()).filter(|p: &PathBuf| !p.as_os_str().is_empty())
            }
            "--links-generation-min" => {
                let n = number(&val()).filter(|&n| n != 0);
                let n = n.unwrap_or_else(|| refuse(&format!("{k} takes a number above 0")));
                f.links.floor = n;
                eprintln!("snc: --links-generation-min {n}: the links generation is raised to at least this");
            }
            "--xnode-hb-ms" => hb = leading_number(&val()) as u32,
            "--xnode-dead-ms" => dead = leading_number(&val()) as u32,
            "--xnode-release-ms" => release = leading_number(&val()) as u32,
            "--xnode-block-ms" => block = leading_number(&val()) as u32,
            "--witness" | "--leases" | "--control" => {
                let to = match k.as_str() {
                    "--witness" => &mut witnesses,
                    "--leases" => &mut leases,
                    _ => &mut control,
                };
                *to = members(&val()).unwrap_or_else(|| refuse(&format!("{k} takes [NAME@]HOST:PORT[,...]")));
            }
            "--rejoin" => {
                let usage = "--rejoin takes STANDBY_PORT,[NAME@]PEER_HOST:ADMIN,[NAME@]PEER_HOST:SEED";
                peers = Some(rejoin(&val()).unwrap_or_else(|| refuse(usage)));
            }
            "--resume-single-copy" => {
                let v = val();
                f.resume = number(&v).filter(|&t| t != u64::MAX);
                if f.resume.is_none() {
                    refuse(&format!("--resume-single-copy takes a term (a whole unsigned number), not '{v}'"));
                }
            }
            "--adopt-role" => {
                f.adopt = Some(match val().as_str() {
                    "primary" => Role::Primary,
                    "standby" => Role::Standby,
                    _ => refuse("--adopt-role takes primary or standby"),
                });
            }
            "--admin-endpoint" => f.admin_endpoint = val(),
            "--lease-authority" => {
                let v = val();
                f.lease_authority = authority(&v).unwrap_or(0);
                if f.lease_authority == 0 {
                    refuse("--lease-authority takes the authority's ID (hex)");
                }
            }
            "--rebind-authority" => {
                f.rebind = rebind(&val());
                if f.rebind.is_none() {
                    refuse("--rebind-authority takes OLD:NEW@F (IDs in hex, F >= 2^32)");
                }
            }
            _ => {
                let Some(&(flag, takes_value, needs)) = WAITING.iter().find(|w| w.0 == k) else {
                    refuse(&format!("unknown flag {k}"));
                };
                if takes_value {
                    val();
                }
                waiting = waiting.or(Some((flag, needs)));
            }
        }
    }
    if let Some((flag, needs)) = waiting {
        not_built(flag, needs);
    }
    if f.halt.is_some() && !f.debug_admin {
        refuse("--debug-barrier is for tests: it needs --debug-admin");
    }
    if tls_dir.is_empty() != cluster_name.is_empty() {
        refuse("snc_server: --tls-dir and --cluster-name go together");
    }
    if tls_dir.is_empty() {
        f.port = f.port.or(Some(7400));
    } else {
        let cpus = allowed_cpus().unwrap_or_default();
        tls::init(tls_dir.as_ref(), &cluster_name, tls::MEMBER, cpus)
            .unwrap_or_else(|why| refuse(&format!("snc_server: --tls-dir {tls_dir}: {why}")));
        let seeded = f.standby.and(f.seed_from.as_deref());
        if (!replica.host.is_empty() && replica.name.is_empty())
            || seeded.is_some_and(|from| named(from).0.is_empty())
            || peers.as_ref().is_some_and(|(_, admin, seed)| admin.name.is_empty() || seed.name.is_empty())
        {
            refuse("snc_server: in TLS mode --replica-of, --seed-from and both --rejoin peers are NAME@HOST:PORT");
        }
        crate::say(format_args!(
            "tls: {cluster_name} as {}, certificate valid {} more days, {}",
            tls::own_name(),
            tls::cert_days(),
            tls::LIBRARY
        ));
    }
    let said = |r: Result<SocketAddrV4, String>, what: &str| match r {
        Ok(at) => at.into(),
        Err(why) => refuse(&format!("snc_server: {what}{why}")),
    };
    f.rejoin = peers.map(|(port, admin, seed)| {
        let at = |m: &Member, chan| said(tls::member(&m.host, m.port, chan, &m.name), "--rejoin: ");
        let at = (at(&admin, Chan::Admin), at(&seed, Chan::Seed));
        Rejoin { port, admin: at.0, seed: format!("{}@{}:{}", seed.name, seed.host, seed.port) }
    });
    for all in [&witnesses, &leases, &control] {
        for (i, m) in all.iter().enumerate().filter(|(_, m)| tls::on() && !m.name.is_empty()) {
            if all[..i].iter().any(|o: &Member| o.name == m.name) {
                refuse(&format!("snc_server: the member name {} is given twice", m.name));
            }
        }
    }
    let watching = witnesses.iter().map(|m| m.host.clone()).collect::<Vec<_>>();
    let dialed =
        |all: Vec<Member>| all.iter().map(|m| said(tls::member(&m.host, m.port, Chan::Witness, &m.name), "")).collect();
    let controls: Vec<String> = control.iter().map(|m| format!("{}:{}", m.host, m.port)).collect();
    (f.witnesses, f.leases) = (dialed(witnesses), dialed(leases));
    let control: Members = controls.into_iter().zip(dialed(control)).collect();
    if f.rebind.is_some_and(|r| f.data_dir.is_none() || f.lease_authority != r.new) {
        refuse("--rebind-authority needs --data-dir and --lease-authority NEW");
    }
    if (f.leases.is_empty() && f.witnesses.is_empty() && control.is_empty()) || f.lease_authority == 0 {
        refuse(
            "snc_server: needs a lease authority: --leases HOST:PORT (or --witness, or --control) and \
             --lease-authority ID (from snc_ctl --control HOST:PORT lease-authority)",
        );
    }
    if f.standby.is_some() && f.data_dir.is_none() {
        refuse("snc_server: --standby needs --data-dir: in memory it would take nothing from a primary, and serve");
    }
    replica.witnessed = !f.witnesses.is_empty();
    if replica.witnessed && replica.host.is_empty() {
        refuse(
            "snc_server: --witness needs --replica-of, the group's other node, on a primary and on a standby: without \
             it the node would acknowledge writes that no other node holds (TC-4)",
        );
    }
    if replica.witnessed && !replica.sync {
        refuse(
            "snc_server: --async-replica with --witness: the witnesses would promote a standby that lacks acknowledged \
             writes (AFR-R-10)",
        );
    }
    if !replica.host.is_empty() {
        if f.data_dir.is_none() {
            refuse("snc_server: --replica-of needs --data-dir: in memory it would serve without its standby");
        }
        if !replica.witnessed && (!replica.sync || !replica.timeout.is_zero()) {
            if !accept_loss {
                refuse(
                    "snc_server: --replica-of without --witness can lose acknowledged writes on failover (AFR-R-10, \
                     R-11); add --witness, --replica-timeout-ms 0 (sync: never continue alone), or \
                     --accept-acked-write-loss",
                );
            }
            crate::say(format_args!(
                "replicating without witnesses: a failover can lose acknowledged writes (--accept-acked-write-loss)"
            ));
        }
        f.replica = Some(replica);
    }
    let by_list = control.is_empty();
    if !by_list || node_id >= 0 {
        let id = u32::try_from(node_id).ok().filter(|_| !by_list && groups.is_empty());
        let (Some(id), Some(dir)) = (id, f.data_dir.as_deref()) else {
            refuse("--control needs --node-id and --data-dir, and replaces --cluster");
        };
        if f.space_uuid.is_some() {
            refuse("--control takes the group's space from the placement map, never --space-uuid (N1)");
        }
        let seat = plane::resolve(&control, dir, id).unwrap_or_else(|why| {
            eprintln!("control: {why}");
            exit(1)
        });
        let p = &seat.placement;
        plane::named(p).unwrap_or_else(|why| refuse(&format!("control: the placement map's admin ports: {why}")));
        let map = p.map();
        (groups, group, member) = (map.groups.clone(), seat.group, seat.member);
        f.space_uuid = Some(p.groups[usize::from(group)].uuid);
        let port = groups[usize::from(group)].members[usize::from(member)].client_port;
        f.port = Some(port).filter(|&p| p != 0).or(f.port);
        crate::say(format_args!(
            "control: node {id}, group {group} member {member}, placement epoch {}{}",
            p.epoch,
            if seat.stored { " (stored map: the control plane did not answer; provisional)" } else { "" }
        ));
        if !f.leases.is_empty() {
            refuse("--leases: with --control, mint leases come from the control members");
        }
        f.leases = control.iter().map(|m| m.1).collect();
        f.home = Some(Home::new(map.into(), group, member));
        f.control = Some(Control { from: control, node: id, seat });
    } else if !groups.is_empty() {
        let map = Map::new(groups.clone()).unwrap_or_else(|why| refuse(&format!("snc_server: refused: {why}")));
        f.home = Some(Home::new(map.into(), group, member));
    }
    if f.home.is_some() {
        let Some(g) = groups.get(usize::from(group)) else {
            let what = if by_list { "--cluster list" } else { "placement map" };
            refuse(&format!("snc_server: --group {group}, but the {what} has {} groups", groups.len()));
        };
        if usize::from(member) >= g.members.len() {
            let n = g.members.len();
            refuse(&format!("snc_server: --member {member}, but group {group} has {n} members"));
        }
        let (want, listed) = (i64::from(g.shards), f.cpus.len() as i64);
        let is = format!(
            "snc_server: group {group} has {want} shards in {}, but",
            if by_list { "--cluster" } else { "the placement map" }
        );
        if shards != 0 && shards != want {
            refuse(&format!("{is} --shards gives {shards}; pass --shards {want} or leave it out"));
        }
        if shards == 0 && listed != 0 && listed != want {
            refuse(&format!("{is} --cpus gives {listed}; list {want} CPUs or add --shards {want}"));
        }
        shards = want;
    }
    if shards == 0 {
        shards = if f.cpus.is_empty() { default_shards() } else { f.cpus.len() as i64 };
        if shards > i64::from(MAX_SHARDS) {
            refuse(&format!(
                "snc_server: {shards} CPUs would give {shards} shards; at most {MAX_SHARDS}, so pass --shards"
            ));
        }
    }
    f.shards = shards as u16;
    f.host = host.parse().unwrap_or_else(|_| {
        refuse(&format!("snc_server: --host {host} is not an IPv4 address (0.0.0.0 is every interface)"))
    });
    if !f.witnesses.is_empty() && f.admin_endpoint.is_empty() && f.host.is_unspecified() {
        refuse(
            "snc_server: --host 0.0.0.0 with --witness needs --admin-endpoint HOST:PORT, the address the witnesses \
             dial this node's admin port at",
        );
    }
    f.standby_host_given = standby_host.is_some();
    f.standby_host = standby_host.map_or(f.host, |h| {
        h.parse().unwrap_or_else(|_| refuse(&format!("snc_server: --standby-host {h} is not an IPv4 address")))
    });
    for h in [f.host, f.standby_host] {
        if !tls::may_dial(h) {
            refuse(&format!(
                "snc_server: binding {h} needs --tls-dir: without it every listener is loopback only \
                 (docs/PORT_AUTHENTICATION_DESIGN.md 5.1)"
            ));
        }
    }
    if tls::on() && by_list && groups.iter().flat_map(|g| &g.members).any(|m| m.name.is_empty()) {
        refuse("snc_server: in TLS mode every --cluster member is NAME@HOST:...");
    }
    if let Some(h) = &mut f.home {
        let mine = h.me().host.clone();
        if let Some(ip) = resolve(&mine).filter(|&ip| !f.host.is_unspecified() && ip != f.host) {
            let (at, is) = (ip.to_string(), if by_list { "--cluster" } else { "the placement map" });
            refuse(&format!(
                "snc_server: {is} names this node (group {group} member {member}) at {mine}{}, but its listeners bind \
                 {}: nothing would answer there. Pass --host {ip} (or --host 0.0.0.0 for every interface), with \
                 --tls-dir off loopback (docs/LISTENER_EXPOSURE.md)",
                if at == mine { String::new() } else { format!(" = {at}") },
                f.host
            ));
        }
        let map = Arc::make_mut(&mut h.map);
        let me = &mut map.groups[usize::from(group)].members[usize::from(member)];
        if let (0, Some(port)) = (me.client_port, f.port) {
            me.client_port = port;
        }
    }
    if f.host.is_loopback()
        && let Some(why) = waits_for(&f, &watching)
    {
        refuse(&format!(
            "snc_server: {why} on another machine, but every listener binds {}: it could not reach this node. Pass \
             --host with this machine's address (or --host 0.0.0.0) and --tls-dir (docs/LISTENER_EXPOSURE.md)",
            f.host
        ));
    }
    if !audit_dir.as_os_str().is_empty() {
        let opened = AuditDir::open(&audit_dir, f.data_dir.as_deref(), f.links.file.as_deref());
        f.audit_dir = Some(opened.unwrap_or_else(|why| refuse(&why)));
    }
    let p = f.ckpt.pacer;
    if p.max_age != 0 && p.target > p.max_age {
        refuse(&format!(
            "--ckpt-target-ms ({}) must not exceed --ckpt-max-age-ms ({})",
            p.target / 1_000_000,
            p.max_age / 1_000_000
        ));
    }
    if p.walk_min > p.walk_max || p.walk_max > p.walk_ceiling {
        refuse(&format!(
            "checkpoint walk: need min <= max <= ceiling (min {} us, max {} us, ceiling {} us; --ckpt-walk-min-us, \
             --ckpt-walk-max-us, --ckpt-walk-ceiling-us)",
            p.walk_min / 1000,
            p.walk_max / 1000,
            p.walk_ceiling / 1000
        ));
    }
    if let Some(v) = env("SNC_CKPT_IO") {
        let known = ckpt_io(&v, "SNC_CKPT_IO");
        known.unwrap_or_else(|| refuse("snc_server: refused: SNC_CKPT_IO must be legacy or dsync"));
        eprintln!("snc: SNC_CKPT_IO={v} overrides ckpt_io");
    }
    if let Some(v) = env("SNC_CKPT_SYNC_TOKENS") {
        let n = number(&v).filter(|&n| n <= 256);
        let n = n.unwrap_or_else(|| refuse("snc_server: refused: SNC_CKPT_SYNC_TOKENS must be 0..256"));
        eprintln!("snc: SNC_CKPT_SYNC_TOKENS={n} overrides ckpt_sync_tokens");
        f.ckpt.sync_tokens = n as u32;
    }
    if let Some(v) = env("SNC_FOLLOWUP_INTAKE") {
        f.intake.on = match v.as_str() {
            "on" => true,
            "off" => false,
            _ => refuse("snc_server: refused: SNC_FOLLOWUP_INTAKE must be on or off"),
        };
        if !f.intake.on {
            (f.intake.window, f.intake.from_links, f.xnode.accounting) = (0, 0, false);
        }
        eprintln!("snc: SNC_FOLLOWUP_INTAKE={v} overrides the follow-up intake gates");
    }
    for (var, max, to) in [
        ("SNC_FOLLOWUP_WINDOW", 1 << 20, &mut f.intake.window),
        ("SNC_EXCHANGE_BUDGET", 1 << 24, &mut f.intake.budget),
        ("SNC_LINK_HOLD_MAX", 1 << 24, &mut f.intake.from_links),
    ] {
        if let Some(v) = env(var) {
            let n = number(&v).filter(|&n| n <= max);
            *to = n.unwrap_or_else(|| refuse(&format!("snc_server: refused: {var} must be a number 0..{max}")));
            eprintln!("snc: {var}={to} overrides the configured value");
        }
    }
    if let Some(v) = env("SNC_XNODE_ACCOUNTING") {
        if v != "on" && v != "off" {
            refuse("snc_server: refused: SNC_XNODE_ACCOUNTING must be on or off");
        }
        f.xnode.accounting = v == "on";
        eprintln!("snc: SNC_XNODE_ACCOUNTING={v} overrides cross-node accounting");
    }
    if f.intake.on && f.intake.budget == 0 {
        refuse(
            "snc_server: refused: follow-up intake: exchange_budget must be at least 1 (exchange_gate false disables it)",
        );
    }
    if !(hb > 0 && hb < dead && dead < release && dead / 3 >= hb && block >= dead) {
        refuse(&format!(
            "snc_server: refused: node-link timers: need 0 < T_hb < T_dead < T_release, T_dead >= 3 T_hb and T_block \
             >= T_dead (xnode_hb_ms {hb}, xnode_dead_ms {dead}, xnode_release_ms {release}, xnode_block_ms {block})"
        ));
    }
    let ns = |ms: u32| u64::from(ms) * 1_000_000;
    f.xnode.times = Times { beat: ns(hb), dead: ns(dead), release: ns(release) };
    (f.xnode.block, f.xnode.host) = (ns(block), f.host);
    for (var, needs) in WAITING_ENV {
        if std::env::var_os(var).is_some_and(|v| !v.is_empty()) {
            not_built(var, needs);
        }
    }
    f
}

/// An ID in hex, not 0.
fn authority(v: &str) -> Option<u64> {
    let hex = v.len() <= 16 && v.bytes().all(|c| c.is_ascii_hexdigit());
    u64::from_str_radix(v, 16).ok().filter(|&id| hex && id != 0)
}

fn rebind(v: &str) -> Option<Rebind> {
    let (old, rest) = v.split_once(':')?;
    let (new, floor) = rest.split_once('@')?;
    let digits = floor.len() <= 20 && floor.bytes().all(|c| c.is_ascii_digit());
    let r = Rebind { old: authority(old)?, new: authority(new)?, floor: floor.parse().ok().filter(|_| digits)? };
    (r.old != r.new && r.floor >= FIRST_BLOCK_LEASE).then_some(r)
}

/// strtoll's reading, as snc_server reads --shards and the ports: leading blanks, a sign, digits; else 0.
fn leading_number(v: &str) -> i64 {
    let v = v.trim_start_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']);
    let (neg, digits) = match v.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let n = digits.bytes().take_while(u8::is_ascii_digit);
    let n = n.fold(0i64, |n, d| n.saturating_mul(10).saturating_add(i64::from(d - b'0')));
    if neg { -n } else { n }
}

/// atof's reading: as much of the front as is a number, else 0.
fn leading_float(v: &str) -> f64 {
    let v = v.trim_start_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']);
    v.char_indices().rev().find_map(|(i, c)| v[..i + c.len_utf8()].parse().ok()).unwrap_or(0.0)
}

/// Nothing but digits.
fn number(v: &str) -> Option<u64> {
    v.parse().ok().filter(|_| v.starts_with(|c: char| c.is_ascii_digit()))
}

/// None: neither of the two there are.
fn ckpt_io(v: &str, from: &str) -> Option<()> {
    if v == "legacy" {
        eprintln!("snc_rs_server: {from} legacy is not offered, only dsync");
        exit(NOT_BUILT)
    }
    (v == "dsync").then_some(())
}

/// Empty counts as unset.
fn env(var: &str) -> Option<String> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(|v| v.to_string_lossy().into_owned())
}

fn positive(flag: &str, v: &str) -> u64 {
    let n = number(v).filter(|&n| n != 0);
    n.unwrap_or_else(|| refuse(&format!("{flag} takes a positive number")))
}

fn uuid(v: &str) -> Option<[u8; 16]> {
    let h: String = v.chars().filter(|&c| c != '-').collect();
    let digits = h.len() == 32 && h.bytes().all(|c| c.is_ascii_hexdigit());
    u128::from_str_radix(&h, 16).ok().filter(|&n| digits && n != 0).map(u128::to_be_bytes)
}

/// Who, from another machine, has to reach a port of this node.
fn waits_for(f: &Flags, witnesses: &[String]) -> Option<String> {
    let far = |host: &str| resolve(host).is_some_and(|ip| !is_this_machine(ip));
    let replica = f.replica.as_ref().map(|r| r.host.as_str());
    let seed = f.seed_from.as_deref().and_then(|from| Some(named(from).1.rsplit_once(':')?.0));
    let seed = seed.filter(|_| f.standby.is_some() && !f.standby_host_given);
    let witness = witnesses.iter().rfind(|h| f.admin_port != 0 && far(h));
    let watched = witness.map(|h| format!("--witness {h} polls this node's admin port"));
    let seeds = replica.filter(|h| f.seed_port != 0 && far(h));
    let primary = seed.filter(|h| far(h));
    let peer = f.rejoin.as_ref().map(|r| r.admin.ip().to_string()).filter(|h| far(h));
    watched
        .or_else(|| seeds.map(|h| format!("--replica-of {h} fetches seeds from --seed-port")))
        .or_else(|| primary.map(|h| format!("--seed-from {h} is the primary, which dials this standby")))
        .or_else(|| peer.map(|h| format!("--rejoin {h} dials this node")))
}

/// `[NAME@]AT`
fn named(v: &str) -> (&str, &str) {
    v.split_once('@').unwrap_or(("", v))
}

struct Member {
    name: String,
    host: String,
    port: u16,
}

fn members(list: &str) -> Option<Vec<Member>> {
    list.split(',')
        .map(|entry| {
            let (name, at) = named(entry);
            let (host, port) = at.rsplit_once(':')?;
            let digits = (1..=5).contains(&port.len()) && port.bytes().all(|c| c.is_ascii_digit());
            let port = port.parse().ok().filter(|&p| digits && p != 0)?;
            let ok = !host.is_empty() && (name.is_empty() || tls::valid_name(name));
            ok.then(|| Member { name: name.into(), host: host.into(), port })
        })
        .collect()
}

/// Where this node then listens, and the other one's admin and seed ports.
fn rejoin(v: &str) -> Option<(u16, Member, Member)> {
    let one = |v: &str| members(v)?.into_iter().next();
    let (port, rest) = v.split_once(',')?;
    let (admin, seed) = rest.split_once(',')?;
    let (port, admin, seed) = (one(&format!("here:{port}"))?.port, one(admin)?, one(seed)?);
    (seed.host.as_str(), 0).to_socket_addrs().ok()?.find(SocketAddr::is_ipv4)?;
    Some((port, admin, seed))
}

/// The CPUs this process may run on. Not `available_parallelism`, which a CPU quota also narrows.
fn default_shards() -> i64 {
    allowed_cpus().map(|c| c.len() as i64).unwrap_or_else(|e| {
        let n = std::thread::available_parallelism().map_or(1, |n| n.get());
        eprintln!("snc_server: cannot read this process's CPUs ({e}); {n} shards, one per online CPU");
        n as i64
    })
}
