//! Shards behind wire protocol v0 (include/snc/wire.h): EXEC, CREATE, DELETE, TOPOLOGY, CLUSTER,
//! started with snc_server's command line (flags.rs) and answering part of its admin port (admin.rs).
//! One pinned thread per shard serves the shard's own port (worker.rs).

use std::io::{self, Write};
use std::net::{SocketAddrV4, TcpListener};
use std::path::Path;
use std::process::{abort, exit};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use snc_core::conn::{Conns, Waker};
use snc_core::lease::Leases;
use snc_core::trace::Caller;
use snc_core::wal::{errno, strerror};
use snc_core::{
    Checkpointer, Config, Decided, OpenError, Order, Progress, Replica, Shard, Shipped, Talk, allowed_cpus,
    block_stop_signals, pin_to_cpu, recover, set_backlog, wait_signal,
};

#[path = "snc_rs_server/admin.rs"]
mod admin;
#[path = "snc_rs_server/audit.rs"]
mod audit;
#[path = "snc_rs_server/control.rs"]
mod control;
#[cfg(test)]
#[path = "../../tests/hostile/each.rs"]
mod each;
#[path = "snc_rs_server/flags.rs"]
mod flags;
#[path = "snc_rs_server/gauges.rs"]
mod gauges;
#[path = "snc_rs_server/moves.rs"]
mod moves;
#[path = "snc_rs_server/plane.rs"]
mod plane;
#[cfg(test)]
#[path = "../../tests/common/rng.rs"]
mod rng;
#[path = "snc_rs_server/start.rs"]
mod start;
#[path = "snc_rs_server/witnesses.rs"]
mod witnesses;
#[path = "snc_rs_server/worker.rs"]
mod worker;

use control::{Control, Desks, Timed};
use moves::{Moves, Settings};
use plane::Plane;
use witnesses::{Duty, Witnesses};
use worker::Desk;

fn main() {
    // A shard that stops takes the process with it, as in C++: its objects must not just go quiet.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        report(p);
        abort()
    }));
    let _caller = Caller::enter("start");
    let mut flags = flags::parse(std::env::args_os().skip(1));
    let (host, port) = (flags.host, flags.port);
    let standby_at = if flags.standby_host_given {
        format!(", standby replication on {}", flags.standby_host)
    } else {
        String::new()
    };
    let reach = match host {
        h if h.is_loopback() => ", loopback only",
        h if h.is_unspecified() => ", every interface",
        _ => "",
    };
    say(format_args!("snc_server: listening on {host}{reach} (--host){standby_at}"));
    // Before any thread starts, so each inherits it.
    block_stop_signals();
    // The ports come before the directory: a start that cannot have them makes nothing.
    let wakers: Vec<Waker> = (0..flags.shards).map(|_| Waker::new().unwrap_or_else(|e| die("eventfd", e))).collect();
    let listeners = (0..flags.shards).map(|s| {
        let p = port?.wrapping_add(s);
        let l = TcpListener::bind((host, p)).unwrap_or_else(|e| match e.raw_os_error() {
            Some(23 | 24 | 105) => die("socket", e), // ENFILE, EMFILE, ENOBUFS: only the socket call says so
            _ => die(&format!("bind {host}:{p}"), e),
        });
        Some(l)
    });
    let conns: Vec<Conns> = listeners
        .zip(&wakers)
        .map(|(l, w)| Conns::new(l, w.clone()).unwrap_or_else(|(call, e)| die(call, e)))
        .collect();
    let endpoint = Some(flags.admin_endpoint.clone()).filter(|e| !e.is_empty());
    let endpoint = endpoint.unwrap_or_else(|| format!("{host}:{}", flags.admin_port));
    let group = flags.home.as_ref().map_or(String::new(), |h| format!(" {}", h.group));
    let mut who = Witnesses { all: flags.witnesses.clone(), space: String::new(), endpoint, old: false, group };
    let mut cfg = Config::default();
    let begun = start::decide(&mut flags, &mut who, &mut cfg);
    let (dir, standby) = (flags.data_dir.as_deref(), flags.standby);
    let links = standby.into_iter().flat_map(|base| (0..flags.shards).map(move |s| base.wrapping_add(s)));
    let links: Vec<TcpListener> = links
        .map(|p| {
            let at = (flags.standby_host, p);
            TcpListener::bind(at).unwrap_or_else(|e| {
                eprintln!("snc_server: not started: standby cannot listen on {}:{p}: {}", at.0, strerror(&e));
                exit(1)
            })
        })
        .collect();
    if flags.space_uuid.is_some()
        && flags.control.is_none()
        && standby.is_none()
        && dir.is_some_and(|d| matches!(recover(d), Err(OpenError::NotInitialized)))
    {
        eprintln!(
            "snc_server: not started: a new primary's space UUID is generated, or comes from the --control \
             placement map, never supplied (N1): start it without one, then start its standby with the UUID it reports"
        );
        exit(1);
    }
    let members = if flags.leases.is_empty() { flags.witnesses } else { flags.leases };
    let leases = Leases::from_witnesses(flags.lease_authority, members);
    let allowed = allowed_cpus().unwrap_or_default();
    // Not being able to pin is no error.
    let pin = |s: u16| {
        let listed = flags.cpus.get(usize::from(s) % flags.cpus.len().max(1));
        let cpu = listed.and_then(|&c| usize::try_from(c).ok());
        if let Some(cpu) = cpu.or_else(|| allowed.get(usize::from(s) % allowed.len().max(1)).copied()) {
            let _ = pin_to_cpu(cpu);
        }
    };
    let replica = flags.replica.map(|r| Replica { cpus: allowed.clone(), ..r });
    let placement = flags.control.as_ref().map(|c| {
        let (from, p, dir) = (c.from.clone(), &c.seat.placement, dir.map(Path::to_owned));
        let (cluster, epoch) = (p.cluster, p.epoch);
        Arc::new(move || {
            let p = plane::decided(&from, cluster)?;
            if let Some(dir) = dir.as_ref().filter(|_| p.epoch > epoch) {
                let kept = plane::keep(dir, "placement", &p.to_string());
                kept.inspect_err(|why| eprintln!("control: {why}: placement epoch {} is not adopted", p.epoch)).ok()?;
            }
            Some(p)
        }) as Decided
    });
    let cfg = Config {
        allow_unchecked: flags.placement_unchecked,
        io_fence_adopt: flags.io_fence_adopt,
        admission: flags.admission,
        intake: flags.intake,
        ckpt: flags.ckpt,
        rebind: flags.rebind,
        standby: standby.is_some(),
        replica: replica.clone(),
        seeds: (flags.seed_port != 0).then(|| SocketAddrV4::new(flags.host, flags.seed_port)),
        seed_from: flags.seed_from,
        uuid: flags.space_uuid,
        cluster: flags.home.clone(),
        placement,
        halt: flags.halt,
        links: flags.links,
        xnode: flags.xnode,
        ..cfg
    };
    let notify = |s: u16| {
        let waker = wakers[usize::from(s)].clone();
        Box::new(move || waker.wake()) as Box<dyn Fn() + Send>
    };
    let opened = match dir {
        Some(dir) => Shard::start(dir, &leases, &cfg, flags.shards, pin, notify).map(|(c, all)| (Some(c), all)),
        None => Shard::in_memory(&leases, flags.shards, &cfg).map(|all| (None, all)),
    };
    let (checkpointer, mut shards) = opened.unwrap_or_else(|e| refuse(e, dir));
    if let Some((took, remapped)) = checkpointer.as_ref().and_then(|c| Some((c.first?, c.remapped))) {
        let why = if remapped { " (shard count changed)" } else { "" };
        say(format_args!("recovery: checkpoint before serving{why} in {:.2}s", took.as_secs_f64()));
    }
    if let Some((c, dir)) = flags.control.as_ref().zip(dir) {
        if flags.space_uuid != Some(shards[0].space_uuid()) {
            eprintln!("control: this data directory holds another space than its group's");
            exit(1);
        }
        let epoch = shards[0].home().map_or(0, |h| h.map.epoch);
        plane::confirm(dir, c.node, &c.seat, epoch).unwrap_or_else(|why| {
            eprintln!("control: {why}");
            exit(1)
        });
    }
    let ports = port.map_or("none".into(), |p| format!("{p}-{}", u32::from(p) + u32::from(flags.shards) - 1));
    eprintln!(
        "snc_rs_server: ports {ports} objects {} durable_lsn {} torn_tails {} direct_io {}",
        shards.iter().map(|s| s.objects().count()).sum::<usize>(),
        shards.iter().filter_map(Shard::wal).map(|w| w.durable_lsn()).max().unwrap_or(0),
        shards.iter().map(Shard::torn_tails).sum::<u64>(),
        shards.iter().all(Shard::direct_io)
    );
    let uuid: String = shards[0].space_uuid().iter().map(|b| format!("{b:02x}")).collect();
    say(format_args!(
        "snc_server shards={} ports {ports} durability={} mint_local={}",
        shards.len(),
        if dir.is_some() { "DURABLE (WAL, fdatasync)" } else { "none (in memory)" },
        u8::from(flags.mint_local)
    ));
    let (c, p) = (flags.ckpt, flags.ckpt.pacer);
    say(format_args!(
        "ckpt_pacing: pacing={} batch={} min_us={} max_us={} ceiling_us={} step_us={} update_us={} target_ms={} \
         max_age_ms={}",
        if c.pacing { "on" } else { "off" },
        c.batch,
        p.walk_min / 1000,
        p.walk_max / 1000,
        p.walk_ceiling / 1000,
        p.walk_step / 1000,
        p.update / 1000,
        p.target / 1_000_000,
        p.max_age / 1_000_000
    ));
    if let Some(h) = &flags.home {
        let m = &h.map;
        let ((lo, hi), link) = (h.range(), h.me().link_port);
        say(format_args!(
            "cluster: group {} of {} (member {}), slots {lo}-{hi}, node links on ports {link}-{} while primary (map crc \
             {:08x}, placement epoch {})",
            h.group,
            m.groups.len(),
            h.member,
            u32::from(link) + u32::from(flags.shards) - 1,
            m.crc(),
            m.epoch
        ));
    }
    if dir.is_some() {
        let role = match (standby, &replica) {
            (Some(p), _) => format!("  standby, listening on {p}-{}", u32::from(p) + u32::from(flags.shards) - 1),
            (_, Some(r)) => {
                format!("  replicating to {}:{} ({})", r.host, r.port, if r.sync { "sync" } else { "async" })
            }
            _ => String::new(),
        };
        say(format_args!("space uuid {uuid}{role}"));
        for (s, l) in shards.iter_mut().zip(links) {
            s.listen(l, flags.standby_reads).unwrap_or_else(|e| die("the replication listener", e));
        }
    }
    let (progress, home) = (shards[0].progress().clone(), shards[0].home().cloned());
    let not_ready = begun.load(Relaxed);
    if not_ready != 0 {
        let term = progress.term.load(Relaxed);
        progress.record.name(term);
        progress.record.alone(term, true);
    }
    let cfg = worker::Config {
        mint_local: flags.mint_local,
        group_commit: flags.group_commit,
        spin: flags.spin,
        pending_budget: flags.pending_budget,
    };
    let stop = worker::Stop::new(flags.shards);
    let (team, desks) = worker::team(shards, &wakers, &stop, cfg);
    let desks: Arc<[_]> = desks.into();
    let timed = Arc::new(Timed::default());
    let orders = checkpointer.as_ref().map(Checkpointer::orders);
    let plane = flags.control.zip(home).zip(dir).map(|((c, home), dir)| {
        let own = (dir.to_path_buf(), c.seat.placement.cluster);
        Arc::new(Plane::new(c.from, own, home, Desks(desks.clone()), progress.clone()))
    });
    let admin = (flags.admin_port != 0).then(|| {
        let at = flags.admin_port as u16;
        let listener =
            TcpListener::bind((host, at)).and_then(|l| set_backlog(&l, 256).map(|()| l)).unwrap_or_else(|e| {
                eprintln!("cannot listen on admin port {host}:{at}: {}", strerror(&e));
                exit(1)
            });
        let copies = match &replica {
            _ if dir.is_none() => 0,
            Some(r) if r.witnessed || (r.sync && r.timeout.is_zero()) => 2,
            _ => 1,
        };
        let what = admin::Role { copies, primary: replica.is_some() };
        let settings = Settings { turns: flags.move_units.then_some(flags.move_turns) };
        let moves = plane.clone().map(|p| Moves::new(desks.clone(), p, progress.clone(), settings));
        let (audit, debug) = (flags.audit_dir, flags.debug_admin);
        let shared = (desks.clone(), timed.clone(), progress.clone());
        let node = admin::Node::new(uuid.clone(), shared, orders.clone(), (what, moves), audit, debug, flags.keep);
        admin::start(listener, node).unwrap_or_else(|e| die("the admin port", e))
    });
    thread::scope(|t| {
        for ((s, w), conns) in (0..).zip(team).zip(conns) {
            let named = thread::Builder::new().name(format!("shard-{s}"));
            let started = named.spawn_scoped(t, move || {
                pin(s);
                if let Err((call, e)) = w.serve(conns) {
                    die(call, e);
                }
            });
            started.unwrap_or_else(|e| die("shard thread", e));
        }
        let (watch_no_more, unwatched) = channel();
        let watch = plane.clone().map(|p| thread::spawn(move || p.watch(unwatched)));
        let (report_no_more, over) = channel();
        let report = flags.report.map(|every| {
            let (desks, progress) = (desks.clone(), progress.clone());
            thread::spawn(move || reports(every, &desks, &progress, over))
        });
        let (ask_no_more, stopped) = channel();
        let witnesses = (!who.all.is_empty() && checkpointer.is_some()).then_some(Witnesses { space: uuid, ..who });
        let duty = witnesses.clone().map(|who| {
            let talk = Talk::started(not_ready);
            let duty = Duty::new(who, Desks(desks.clone()), progress, talk);
            thread::spawn(move || duty.run(stopped))
        });
        let control = checkpointer.map(|ckpt| {
            let (every, session_ttl_s, desks) = (flags.checkpoint, flags.session_ttl_s, Desks(desks));
            Control { ckpt, every, session_ttl_s, desks, timed, leases, plane, replica, witnesses, refused: None }
                .start()
        });
        while wait_signal() {
            let _ = orders.as_ref().map(|to| to.send(Order::Promote { term: 0, force: false }));
        }
        drop((ask_no_more, watch_no_more, report_no_more));
        if let Some(r) = report {
            let _ = r.join();
        }
        if let Some(w) = watch {
            let _ = w.join();
        }
        if let Some(d) = duty {
            let _ = d.join();
        }
        if let Some(c) = control {
            c.stop();
        }
        if let Some(node) = admin {
            node.stop();
        }
        stop.stop(&wakers);
        exit(0)
    });
}

/// Says every so often how the other node is, until `over` is closed.
fn reports(every: Duration, desks: &[Desk], progress: &Progress, over: Receiver<()>) {
    let begun = Instant::now();
    let mut next = every;
    while over.recv_timeout(next.saturating_sub(begun.elapsed())) == Err(RecvTimeoutError::Timeout) {
        next += every;
        let all: Vec<_> = desks.iter().map(|d| d.ask(|s| (s.shard.pair(), s.shard.link()))).collect();
        let t = begun.elapsed().as_secs_f64();
        if progress.standby.load(Relaxed) {
            let links: Vec<_> = all.iter().map(|a| a.1.unwrap_or_default()).collect();
            let (live, records) = (links.iter().all(|l| l.live), links.iter().map(|l| l.records).sum::<u64>());
            say(format_args!("report t={t:.2} standby live={} records={records}", u8::from(live)));
        } else {
            let pairs: Vec<_> = all.iter().map(|a| a.0.unwrap_or_default()).collect();
            let mib = |of: fn(&Shipped) -> u64| pairs.iter().map(|p| of(&p.shipped)).sum::<u64>() as f64 / 1_048_576.0;
            say(format_args!(
                "report t={t:.2} live={} lost={} lag={} shipped_mib={:.1} from_disk_mib={:.1}",
                u8::from(pairs.iter().all(|p| p.live)),
                u8::from(pairs.iter().any(|p| p.lost)),
                pairs.iter().map(|p| p.unacked).sum::<u64>(),
                mib(|s| s.all),
                mib(|s| s.from_disk)
            ));
        }
    }
}

/// println! panics once the reader of stdout is gone.
fn say(line: std::fmt::Arguments) {
    let _ = writeln!(io::stdout(), "{line}");
}

/// Says why it does not start as snc_server does, with its exit status.
fn refuse(e: OpenError, dir: Option<&Path>) -> ! {
    let why = match e {
        OpenError::Io(e) => storage(&errno(&e)),
        OpenError::Storage(m) => storage(&format!("{m} (errno 0)")),
        e => text(e, dir),
    };
    eprintln!("snc_server: not started: {why}");
    exit(1)
}

fn text(e: OpenError, dir: Option<&Path>) -> String {
    let dir = dir.unwrap_or(Path::new("")).display();
    match e {
        OpenError::Io(e) => errno(&e),
        OpenError::Storage(m) => m,
        OpenError::InUse => format!("data directory {dir} is in use by another engine (its lock is held)"),
        OpenError::NotInitialized | OpenError::AlreadyInitialized => format!("no valid SNC superblock in {dir}"),
        OpenError::Unsupported(m) | OpenError::Corrupt(m) | OpenError::Lease(m) | OpenError::Placement(m) => m,
    }
}

fn storage(m: &str) -> ! {
    eprintln!("snc storage: {m}");
    abort()
}

fn die(what: &str, e: io::Error) -> ! {
    eprintln!("{what}: {}", strerror(&e));
    exit(1)
}
