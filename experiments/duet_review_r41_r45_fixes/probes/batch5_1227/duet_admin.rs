#![allow(unused, dead_code)]

mod common;

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use common::{Rng, seed};
use snc_core::account::*;
use snc_core::lease::Leases;
use snc_core::testdir::{TestDir, free_ports, snapshot};
use snc_core::wal::{self, Record};
use snc_core::{Durability, ExecOptions, ObjectId, OpenError, Reply, Shard, Status, init, owner, replay};

const EXEC: u8 = 1;
const CREATE: u8 = 2;
const DELETE: u8 = 3;
const TOPOLOGY: u8 = 4;
const CLUSTER: u8 = 5;
const ALLOW_UNDURABLE: u8 = 1;
const APPLIED: u8 = 2;
const RESP_DURABLE: u8 = 1;
const RESP_FORWARDED: u8 = 2;

/// A server being started briefly holds copies of this process's descriptors, a shard's lock included.
static ONE: Mutex<()> = Mutex::new(());

/// A server of either engine, and one connection to each of its shards.
struct Client {
    child: Child,
    conns: Vec<TcpStream>,
    /// The shard asked.
    entry: usize,
    next_req: u64,
}

/// A one-witness lease authority beside the C++ server (docs/AFR_LEASE_BLOCKS_FIRST_START.md LB-3),
/// its identity asked once and pinned for every start.
struct Authority {
    child: Child,
    port: u16,
    id: String,
}

impl Authority {
    fn start(bin: &Path, state: &Path) -> Authority {
        let port = free_ports(1);
        let child = Command::new(bin.with_file_name("snc_witness"))
            .args(["--port", &port.to_string(), "--new-state", "1", "--state"])
            .arg(state)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let id = loop {
            let out = Command::new(bin.with_file_name("snc_ctl"))
                .args(["--control", &format!("127.0.0.1:{port}"), "lease-authority"])
                .output()
                .unwrap();
            if out.status.success() {
                break String::from_utf8(out.stdout).unwrap().trim().to_string();
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "no lease authority identity from snc_witness on {port}"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        Authority { child, port, id }
    }

    fn leases(&self) -> Leases {
        Leases::from_witnesses(u64::from_str_radix(&self.id, 16).unwrap(), vec![([127, 0, 0, 1], self.port).into()])
    }
}

impl Drop for Authority {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Client {
    fn start(bin: &Path, dir: &Path, auth: &Authority, shards: u16) -> Client {
        Self::start_with(bin, dir, auth, shards, &[])
    }

    /// The admin port follows the shards'.
    fn start_with(bin: &Path, dir: &Path, auth: &Authority, shards: u16, flags: &[&str]) -> Client {
        let port = free_ports(shards + 1);
        let child = Command::new(bin)
            .args([
                "--shards",
                &shards.to_string(),
                "--port",
                &port.to_string(),
                "--leases",
                &format!("127.0.0.1:{}", auth.port),
            ])
            .args(["--lease-authority", &auth.id, "--data-dir"])
            .arg(dir)
            .args(["--admin-port", &(port + shards).to_string()])
            .args(flags)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let connect = |port| loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(c) => {
                    c.set_nodelay(true).unwrap();
                    break c;
                }
                Err(_) if start.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => panic!("{} did not listen on {port}: {e}", bin.display()),
            }
        };
        let conns = (port..port + shards).map(connect).collect();
        connect(port + shards);
        Client { child, conns, entry: 0, next_req: 1 }
    }

    fn call(&mut self, kind: u8, flags: u8, op: u32, target: ObjectId, expected_version: u64, args: &[u8]) -> Reply {
        let mut f = Vec::with_capacity(48 + args.len());
        f.extend_from_slice(&((48 + args.len()) as u32).to_le_bytes());
        f.extend_from_slice(&[kind, flags, 0, 0]);
        f.extend_from_slice(&op.to_le_bytes());
        f.extend_from_slice(&0u32.to_le_bytes());
        f.extend_from_slice(&self.next_req.to_le_bytes());
        f.extend_from_slice(&target.to_bytes());
        f.extend_from_slice(&expected_version.to_le_bytes());
        f.extend_from_slice(args);
        let conn = &mut self.conns[self.entry];
        conn.write_all(&f).unwrap();
        let mut h = [0u8; 48];
        conn.read_exact(&mut h).unwrap();
        let len = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
        assert_eq!(u64::from_le_bytes(h[16..24].try_into().unwrap()), self.next_req);
        self.next_req += 1;
        let mut result = vec![0u8; len - 48];
        conn.read_exact(&mut result).unwrap();
        let (id, shards) = (ObjectId::from_bytes(&h[24..40]), self.conns.len() as u16);
        assert_eq!(u16::from_le_bytes(h[10..12].try_into().unwrap()), owner(id, shards));
        let foreign = !matches!(kind, TOPOLOGY | CLUSTER)
            && (kind != CREATE || !target.is_null())
            && usize::from(owner(target, shards)) != self.entry;
        assert_eq!(h[5] & RESP_FORWARDED != 0, foreign, "kind {kind} for {target} at shard {}", self.entry);
        let status = match u16::from_le_bytes(h[6..8].try_into().unwrap()) {
            0 => Status::Ok,
            1 => Status::NotFound,
            2 => Status::TypeMismatch,
            3 => Status::UnknownOp,
            4 => Status::BadArgs,
            5 => Status::VersionConflict,
            6 => Status::App,
            s => panic!("C++ status {s} has no Rust counterpart"),
        };
        Reply {
            status,
            app_code: u16::from_le_bytes(h[8..10].try_into().unwrap()),
            version: u64::from_le_bytes(h[40..48].try_into().unwrap()),
            durable: h[5] & RESP_DURABLE != 0,
            id,
            result,
        }
    }

    fn admin(&self, line: &str) -> String {
        let port = self.conns[0].peer_addr().unwrap().port() + self.conns.len() as u16;
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(format!("{line}\n").as_bytes()).unwrap();
        let mut reply = String::new();
        s.read_to_string(&mut reply).unwrap();
        assert!(reply.ends_with('\n'), "{line}: {reply:?}");
        reply.trim_end().into()
    }

    fn facts(&self, line: &str) -> Vec<(String, String)> {
        let reply = self.admin(line);
        let all = reply.split(' ').map(|t| t.split_once('=').unwrap_or_else(|| panic!("{line}: {t}")));
        all.map(|(k, v)| (k.into(), v.into())).collect()
    }

    fn fact(&self, line: &str, key: &str) -> u64 {
        self.facts(line).into_iter().find(|f| f.0 == key).unwrap().1.parse().unwrap()
    }

    fn kill(self) {}
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One generated request, applied to both engines.
fn cxx_bin() -> PathBuf {
    std::env::var_os("SNC_CXX_SERVER").expect("set SNC_CXX_SERVER to a built snc_server").into()
}

fn keys(r: &str) -> Vec<String> {
    r.split(' ').map(|t| t.split_once('=').map_or(format!("<{t}>"), |(k, _)| k.to_string())).collect()
}

/// DUET PROBE: odd lines and busy states, both engines.
#[test]
#[ignore]
fn duet_admin_lines() {
    let cxx = cxx_bin();
    let rust = Path::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    let w = TestDir::new("duet-admin");
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let mut report = Vec::new();
    for (shards, debug, budgets) in [(2u16, true, true), (1, false, false), (3, true, false)] {
        let both = [(&*cxx, "c"), (rust, "r")].map(|(bin, name)| {
            let tag = format!("{name}{shards}{debug}");
            let (dir, out) = (w.path().join(&tag), w.path().join(format!("{tag}-out")));
            std::fs::create_dir(&out).unwrap();
            let mut flags = vec!["--audit-dir", out.to_str().unwrap()];
            if debug {
                flags.push("--debug-admin");
            }
            if budgets {
                flags.extend(["--wal-buffer-budget-bytes", "1", "--pending-budget", "1"]);
            }
            let mut e = Client::start_with(bin, &dir, &auth, shards, &flags);
            let mut ids = Vec::new();
            for i in 0..12 {
                e.entry = i % shards as usize;
                ids.push(e.call(CREATE, 0, TYPE_ID, ObjectId::NULL, 0, &create_args(i as i64, 1, b"a@b", b"n")).id);
            }
            // Bursts in one write so that budgets refuse: raw frames on shard 0's connection.
            let mut burst = Vec::new();
            for (k, id) in ids.iter().enumerate() {
                let args = amount_args(7, 1);
                let mut f = Vec::new();
                f.extend_from_slice(&((48 + args.len()) as u32).to_le_bytes());
                f.extend_from_slice(&[EXEC, if k % 2 == 0 { APPLIED } else { 0 }, 0, 0]);
                f.extend_from_slice(&OP_DEPOSIT.to_le_bytes());
                f.extend_from_slice(&0u32.to_le_bytes());
                f.extend_from_slice(&(1000 + k as u64).to_le_bytes());
                f.extend_from_slice(&id.to_bytes());
                f.extend_from_slice(&0u64.to_le_bytes());
                f.extend_from_slice(&args);
                burst.extend(f);
            }
            let c = &mut e.conns[0];
            c.write_all(&burst).unwrap();
            let mut statuses = Vec::new();
            for _ in 0..ids.len() {
                let mut h = [0u8; 48];
                c.read_exact(&mut h).unwrap();
                let len = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
                let mut b = vec![0u8; len - 48];
                c.read_exact(&mut b).unwrap();
                statuses.push((u64::from_le_bytes(h[16..24].try_into().unwrap()), u16::from_le_bytes([h[6], h[7]])));
            }
            statuses.sort();
            std::thread::sleep(Duration::from_millis(30));
            (e, out, statuses)
        });
        report.push(format!("== shards {shards} debug {debug} budgets {budgets}"));
        report.push(format!("burst C++  {:?}", both[0].2));
        report.push(format!("burst Rust {:?}", both[1].2));
        let lines = [
            "HEALTH", "STATUS", "RESOURCES", "GAUGES", "GAUGES 0", "AUDIT", "GAUGES ", "GAUGES +1", "GAUGES 01", "GAUGES 0 ",
            "GAUGES\t0", "GAUGES 99999999999999999999", "GAUGES 3", "HEALTH\r", "STATUS\r", "AUDIT ", "AUDIT  x", "AUDIT -x",
            "AUDIT x.", "AUDIT ..", "AUDIT a\tb", "DEBUG STALL 0 1 2", "DEBUG STALL  0 1", "DEBUG STALL 0 +5",
            "DEBUG STALL 0 0", "DEBUG STALL", "DEBUG STALL ", "DEBUG X", "DEBUG ", "PROMOTE x", "", " ", "KEEP", "QUIT",
            "STATUS STATUS",
        ];
        let mut mism = 0;
        for line in lines {
            let [c, r] = both.each_ref().map(|(e, _, _)| e.admin(line));
            let same = if c.contains('=') && r.contains('=') && !c.starts_with("NO") {
                keys(&c) == keys(&r)
            } else {
                c == r
            };
            if !same {
                mism += 1;
                report.push(format!("DIFF {line:?}\n  C++:  {}\n  Rust: {}", &c[..c.len().min(300)], &r[..r.len().min(300)]));
            }
        }
        // Values of the counted gauges after the refusals.
        for line in ["GAUGES 0"] {
            let [c, r] = both.each_ref().map(|(e, _, _)| e.admin(line));
            let pick = |s: &str| -> Vec<String> {
                s.split(' ').filter(|t| ["refused_", "waiters_", "pending_", "wal_next_lsn", "wal_durable_lsn", "wal_active_bytes_peak", "wal_buffer_cap", "wal_flushes", "waiter_bytes"].iter().any(|k| t.contains(k))).map(String::from).collect()
            };
            let (pc, pr) = (pick(&c), pick(&r));
            for (a, b) in pc.iter().zip(&pr) {
                if a != b {
                    report.push(format!("VALUE {line}: C++ {a} Rust {b}"));
                }
            }
        }
        for line in ["STATUS", "RESOURCES", "HEALTH"] {
            let [c, r] = both.each_ref().map(|(e, _, _)| e.facts(line));
            for (a, b) in c.iter().zip(&r) {
                if a.1 != b.1 && !["uuid", "leases", "rss_kb", "hwm_kb", "heap_live", "adm_q_hw", "adm_half_hw", "adm_out_hw"].contains(&&*a.0) {
                    report.push(format!("VALUE {line}: C++ {}={} Rust {}={}", a.0, a.1, b.0, b.1));
                }
            }
        }
        report.push(format!("lines differing: {mism} of {}", lines.len()));
    }
    for l in &report {
        println!("{l}");
    }
    std::fs::write("/tmp/duet772/out/probes/admin_lines_773.txt", report.join("\n") + "\n").unwrap();
}
