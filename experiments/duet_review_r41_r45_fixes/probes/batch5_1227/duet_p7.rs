//! Duet adversarial probes for PR 749's waiter budget (not part of the PR). Run with --test-threads=1 --nocapture.
//! SNC_SHIM: slowio.so (LD_PRELOAD) with SNC_SLOW_SYNC_MS; without it, a long --group-commit-us holds the flush.
//! SNC_P7_CXX: path of a C++ snc_server; the same probes then run against it (with snc_witness beside it).
//! SNC_P7_READS: reads per client (default 200000). SNC_P7_OP: get (200-byte result) or bal (16-byte result).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use snc_core::ObjectId;
use snc_core::account::{self, OP_DEPOSIT, OP_GET, OP_GET_BALANCE, TYPE_ID};
use snc_core::testdir::{TestDir, free_ports, lease_flags};

struct Server {
    child: Child,
    port: u16,
    witness: Option<Child>,
}

fn env_ms() -> Vec<(String, String)> {
    match std::env::var("SNC_SHIM") {
        Ok(s) => vec![
            ("LD_PRELOAD".into(), s),
            ("SNC_SLOW_SYNC_MS".into(), std::env::var("SNC_SLOW_SYNC_MS").unwrap_or("300".into())),
        ],
        Err(_) => vec![],
    }
}

impl Server {
    fn start(dir: &TestDir, extra: &[&str]) -> Server {
        let port = free_ports(1);
        std::fs::create_dir_all(dir.path()).unwrap();
        let group: Vec<String> = if std::env::var("SNC_SHIM").is_ok() {
            vec![]
        } else {
            vec!["--group-commit-us".into(), std::env::var("SNC_P7_GROUP_US").unwrap_or("2000000".into())]
        };
        let (mut c, witness) = match std::env::var_os("SNC_P7_CXX") {
            Some(bin) => {
                let bin = PathBuf::from(bin);
                let wport = free_ports(1);
                let w = Command::new(bin.with_file_name("snc_witness"))
                    .args(["--port", &wport.to_string(), "--new-state", "1", "--state"])
                    .arg(dir.path().join("wstate"))
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                let t = Instant::now();
                let id = loop {
                    let out = Command::new(bin.with_file_name("snc_ctl"))
                        .args(["--control", &format!("127.0.0.1:{wport}"), "lease-authority"])
                        .output()
                        .unwrap();
                    if out.status.success() {
                        break String::from_utf8(out.stdout).unwrap().trim().to_string();
                    }
                    assert!(t.elapsed() < Duration::from_secs(20));
                    sleep(Duration::from_millis(50));
                };
                let mut c = Command::new(&bin);
                c.args(["--leases", &format!("127.0.0.1:{wport}"), "--lease-authority", &id]);
                (c, Some(w))
            }
            None => {
                let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"));
                c.args(lease_flags());
                (c, None)
            }
        };
        c.args(["--shards", "1", "--port", &port.to_string(), "--data-dir"])
            .arg(dir.path().join("data"))
            .args(&group)
            .args(extra)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        for (k, v) in env_ms() {
            c.env(k, v);
        }
        let child = c.spawn().unwrap();
        for _ in 0..400 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return Server { child, port, witness };
            }
            sleep(Duration::from_millis(25));
        }
        panic!("server did not start");
    }

    fn connect(&self) -> TcpStream {
        let s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        s.set_nodelay(true).unwrap();
        s
    }

    fn rss_kb(&self) -> u64 {
        let st = std::fs::read_to_string(format!("/proc/{}/status", self.child.id())).unwrap_or_default();
        st.lines().find_map(|l| l.strip_prefix("VmRSS:")).map_or(0, |v| v.trim().trim_end_matches(" kB").parse().unwrap())
    }

    fn alive(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(w) = &mut self.witness {
            let _ = w.kill();
            let _ = w.wait();
        }
    }
}

fn frame(kind: u8, flags: u8, op: u32, req_id: u64, target: ObjectId, args: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    f.extend_from_slice(&((48 + args.len()) as u32).to_le_bytes());
    f.extend_from_slice(&[kind, flags, 0, 0]);
    f.extend_from_slice(&op.to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes());
    f.extend_from_slice(&req_id.to_le_bytes());
    f.extend_from_slice(&target.to_bytes());
    f.extend_from_slice(&0u64.to_le_bytes());
    f.extend_from_slice(args);
    f
}

fn read_resp(s: &mut TcpStream) -> std::io::Result<(u16, u64, usize)> {
    let mut h = [0u8; 48];
    s.read_exact(&mut h)?;
    let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    let mut body = vec![0u8; len - 48];
    s.read_exact(&mut body)?;
    Ok((u16::from_le_bytes(h[6..8].try_into().unwrap()), u64::from_le_bytes(h[40..48].try_into().unwrap()), len))
}

fn create(s: &mut TcpStream) -> ObjectId {
    s.write_all(&frame(2, 0, TYPE_ID, 1, ObjectId::NULL, &account::create_args(1, 1, b"a@b", b"n"))).unwrap();
    let mut h = [0u8; 48];
    s.read_exact(&mut h).unwrap();
    assert_eq!(u16::from_le_bytes(h[6..8].try_into().unwrap()), 0);
    ObjectId::from_bytes(&h[24..40])
}

struct Tally {
    ok: AtomicU64,
    overloaded: AtomicU64,
    other: AtomicU64,
    closed: AtomicBool,
}

fn reader(mut r: TcpStream) -> (Arc<Tally>, std::thread::JoinHandle<()>) {
    let t = Arc::new(Tally {
        ok: AtomicU64::new(0),
        overloaded: AtomicU64::new(0),
        other: AtomicU64::new(0),
        closed: AtomicBool::new(false),
    });
    let t2 = t.clone();
    let h = spawn(move || {
        loop {
            match read_resp(&mut r) {
                Ok((0, _, _)) => t2.ok.fetch_add(1, Ordering::Relaxed),
                Ok((9, _, _)) => t2.overloaded.fetch_add(1, Ordering::Relaxed),
                Ok(_) => t2.other.fetch_add(1, Ordering::Relaxed),
                Err(_) => {
                    t2.closed.store(true, Ordering::Relaxed);
                    return;
                }
            };
        }
    });
    (t, h)
}

fn read_op() -> u32 {
    match std::env::var("SNC_P7_OP").as_deref() {
        Ok("bal") => OP_GET_BALANCE,
        _ => OP_GET,
    }
}

fn reads() -> u64 {
    std::env::var("SNC_P7_READS").ok().and_then(|s| s.parse().ok()).unwrap_or(200_000)
}

fn total(t: &Tally) -> u64 {
    t.ok.load(Ordering::Relaxed) + t.overloaded.load(Ordering::Relaxed) + t.other.load(Ordering::Relaxed)
}

/// One client that reads every answer sends one durable deposit and then N durable reads of that object, all in one go.
#[test]
fn p7a_one_reader_behind_one_write() {
    let dir = TestDir::new("p7a");
    let mut srv = Server::start(&dir, &[]);
    let mut s = srv.connect();
    let id = create(&mut s);
    let (t, h) = reader(s.try_clone().unwrap());
    let n = reads();
    let mut all = frame(1, 0, OP_DEPOSIT, 2, id, &account::amount_args(1, 0));
    for i in 0..n {
        all.extend(frame(1, 0, read_op(), 3 + i, id, &[]));
    }
    let mut w = s.try_clone().unwrap();
    let writer = spawn(move || w.write_all(&all).is_ok());
    let start = Instant::now();
    let mut peak = 0;
    while total(&t) < n + 1 && !t.closed.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(60) {
        peak = peak.max(srv.rss_kb());
        sleep(Duration::from_millis(20));
    }
    let wrote = writer.join().unwrap();
    println!(
        "p7a op={} n={n}: ok={} overloaded={} other={} closed_early={} wrote_all={wrote} alive={} peak_rss={peak}kB secs={:.1}",
        read_op(),
        t.ok.load(Ordering::Relaxed),
        t.overloaded.load(Ordering::Relaxed),
        t.other.load(Ordering::Relaxed),
        t.closed.load(Ordering::Relaxed) && total(&t) < n + 1,
        srv.alive(),
        start.elapsed().as_secs_f64()
    );
    let _ = s.shutdown(Shutdown::Both);
    drop(srv);
    let _ = h.join();
}

/// Writer client pipelines durable deposits on X for some seconds (reading its answers); reader client pipelines
/// durable reads of X and reads every answer. Reports what each got, whether either was closed, and peak memory.
#[test]
fn p7b_writer_and_reader() {
    let dir = TestDir::new("p7b");
    let mut srv = Server::start(&dir, &[]);
    let mut a = srv.connect();
    let id = create(&mut a);
    let mut b = srv.connect();
    let (ta, ha) = reader(a.try_clone().unwrap());
    let (tb, hb) = reader(b.try_clone().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let (st1, st2) = (stop.clone(), stop.clone());
    let sent_a = Arc::new(AtomicU64::new(0));
    let sent_b = Arc::new(AtomicU64::new(0));
    let (sa, sb) = (sent_a.clone(), sent_b.clone());
    let op = read_op();
    let wa = spawn(move || {
        let mut chunk = Vec::new();
        for i in 0..1000u64 {
            chunk.extend(frame(1, 0, OP_DEPOSIT, i, id, &account::amount_args(1, 0)));
        }
        while !st1.load(Ordering::Relaxed) {
            if a.write_all(&chunk).is_err() {
                return;
            }
            sa.fetch_add(1000, Ordering::Relaxed);
        }
    });
    let wb = spawn(move || {
        let mut chunk = Vec::new();
        for i in 0..1000u64 {
            chunk.extend(frame(1, 0, op, i, id, &[]));
        }
        while !st2.load(Ordering::Relaxed) {
            if b.write_all(&chunk).is_err() {
                return;
            }
            sb.fetch_add(1000, Ordering::Relaxed);
        }
    });
    let start = Instant::now();
    let mut peak = 0;
    while start.elapsed() < Duration::from_secs(6) {
        peak = peak.max(srv.rss_kb());
        sleep(Duration::from_millis(20));
    }
    stop.store(true, Ordering::Relaxed);
    // writers may be blocked in write_all (server holds back): wait for answers to catch up
    let deadline = Instant::now() + Duration::from_secs(40);
    while Instant::now() < deadline
        && ((total(&ta) < sent_a.load(Ordering::Relaxed) && !ta.closed.load(Ordering::Relaxed))
            || (total(&tb) < sent_b.load(Ordering::Relaxed) && !tb.closed.load(Ordering::Relaxed)))
    {
        peak = peak.max(srv.rss_kb());
        sleep(Duration::from_millis(50));
    }
    for (name, t, s) in [("writer", &ta, &sent_a), ("reader", &tb, &sent_b)] {
        println!(
            "p7b op={op} {name}: sent>={} ok={} overloaded={} other={} closed={}",
            s.load(Ordering::Relaxed),
            t.ok.load(Ordering::Relaxed),
            t.overloaded.load(Ordering::Relaxed),
            t.other.load(Ordering::Relaxed),
            t.closed.load(Ordering::Relaxed)
        );
    }
    println!("p7b alive={} peak_rss={peak}kB", srv.alive());
    drop(srv);
    let _ = (wa.join(), wb.join(), ha.join(), hb.join());
}

/// APPLIED (non-durable) deposits pipelined behind a slow disk: they wait for nothing, so the waiter budget does not
/// bound them. Reports peak memory (the WAL buffer budget, --wal-buffer-budget-bytes, is not built in Rust).
#[test]
fn p7c_applied_writes_behind_a_slow_disk() {
    let dir = TestDir::new("p7c");
    let mut srv = Server::start(&dir, &[]);
    let mut a = srv.connect();
    let id = create(&mut a);
    let (t, h) = reader(a.try_clone().unwrap());
    let mut chunk = Vec::new();
    for i in 0..1000u64 {
        chunk.extend(frame(1, 2, OP_DEPOSIT, i, id, &account::amount_args(1, 0)));
    }
    let start = Instant::now();
    let mut sent = 0u64;
    let mut peak = 0;
    while start.elapsed() < Duration::from_secs(6) {
        if a.write_all(&chunk).is_err() {
            break;
        }
        sent += 1000;
        peak = peak.max(srv.rss_kb());
    }
    sleep(Duration::from_secs(1));
    peak = peak.max(srv.rss_kb());
    println!(
        "p7c sent={sent} ok={} overloaded={} other={} closed={} alive={} peak_rss={peak}kB",
        t.ok.load(Ordering::Relaxed),
        t.overloaded.load(Ordering::Relaxed),
        t.other.load(Ordering::Relaxed),
        t.closed.load(Ordering::Relaxed),
        srv.alive()
    );
    let _ = a.shutdown(Shutdown::Both);
    drop(srv);
    let _ = h.join();
    let _ = BufReader::new(std::io::empty()).lines();
}
