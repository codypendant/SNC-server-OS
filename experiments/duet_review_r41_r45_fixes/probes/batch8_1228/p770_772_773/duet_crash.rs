// Duet probe (not for the repo): a shard thread panics mid-request under cross-shard load.
// Needs the mutant in duet_panic.patch (shard 1 panics on a call with expected_version 777777 when DUET_PANIC is set).
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::account::{self, OP_DEPOSIT, TYPE_ID};
use snc_core::testdir::{TestDir, free_ports, lease_flags};
use snc_core::{ObjectId, owner};

fn frame(kind: u8, op: u32, req_id: u64, target: ObjectId, expected: u64, args: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    f.extend_from_slice(&((48 + args.len()) as u32).to_le_bytes());
    f.extend_from_slice(&[kind, 0, 0, 0]);
    f.extend_from_slice(&op.to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes());
    f.extend_from_slice(&req_id.to_le_bytes());
    f.extend_from_slice(&target.to_bytes());
    f.extend_from_slice(&expected.to_le_bytes());
    f.extend_from_slice(args);
    f
}

fn read_one(s: &mut TcpStream) -> std::io::Result<(u16, ObjectId)> {
    let mut h = [0u8; 48];
    s.read_exact(&mut h)?;
    let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    s.read_exact(&mut vec![0u8; len - 48])?;
    Ok((u16::from_le_bytes(h[6..8].try_into().unwrap()), ObjectId::from_bytes(&h[24..40])))
}

fn run(shards: u16, trigger_via: u16) {
    let dir = TestDir::new("duetcrash");
    let port = free_ports(shards);
    let mut child = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"))
        .args(["--shards", &shards.to_string(), "--port", &port.to_string(), "--data-dir"])
        .arg(dir.path().join("data"))
        .args(lease_flags())
        .env("DUET_PANIC", "1")
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let conn = |s: u16| loop {
        if let Ok(c) = TcpStream::connect(("127.0.0.1", port + s)) {
            c.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            break c;
        }
        sleep(Duration::from_millis(20));
    };
    // An object owned by each shard, made through that shard (mint_local default).
    let create = frame(2, TYPE_ID, 1, ObjectId::NULL, 0, &account::create_args(0, 1, b"a@b", b"n"));
    let ids: Vec<ObjectId> = (0..shards)
        .map(|s| {
            let mut c = conn(s);
            c.write_all(&create).unwrap();
            let (st, id) = read_one(&mut c).unwrap();
            assert_eq!(st, 0);
            assert_eq!(owner(id, shards), s);
            id
        })
        .collect();
    // Load: every shard's port sends deposits to every other shard's object, without stopping.
    let mut loaders = Vec::new();
    for s in 0..shards {
        for t in 0..shards {
            if s == t {
                continue;
            }
            let id = ids[usize::from(t)];
            let mut c = conn(s);
            let mut w = c.try_clone().unwrap();
            loaders.push(std::thread::spawn(move || {
                std::thread::spawn(move || {
                    let out: Vec<u8> =
                        (0..64).flat_map(|i| frame(1, OP_DEPOSIT, i, id, 0, &account::amount_args(1, 0))).collect();
                    while w.write_all(&out).is_ok() {}
                });
                let mut n = 0u64;
                let t0 = Instant::now();
                loop {
                    match read_one(&mut c) {
                        Ok(_) => n += 1,
                        Err(e) => return (s, t, n, Some(e.kind()), t0.elapsed()),
                    }
                }
            }));
        }
    }
    sleep(Duration::from_millis(500));
    // The trigger: a deposit to shard 1's object, through port `trigger_via`.
    let mut c = conn(trigger_via);
    let mut told = Instant::now();
    let mut tries = 0;
    let trigger_answer = loop {
        tries += 1;
        told = Instant::now();
        if c.write_all(&frame(1, OP_DEPOSIT, 9, ids[1], 777_777, &account::amount_args(1, 0))).is_err() {
            break Err(std::io::ErrorKind::BrokenPipe.into());
        }
        match read_one(&mut c) {
            Ok((9, _)) if tries < 1000 => continue, // refused by admission before it ran
            other => break other,
        }
    };
    eprintln!("trigger tries {tries}");
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break Some(st);
        }
        if told.elapsed() > Duration::from_secs(10) {
            break None;
        }
        sleep(Duration::from_millis(5));
    };
    let exit_after = told.elapsed();
    let alive_ports: Vec<u16> =
        (0..shards).filter(|s| TcpStream::connect(("127.0.0.1", port + s)).is_ok()).collect();
    let _ = child.kill();
    let _ = child.wait();
    let mut err = String::new();
    child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    let ends: Vec<_> = loaders.into_iter().map(|l| l.join().unwrap()).collect();
    eprintln!(
        "shards={shards} via={trigger_via} trigger_answer={trigger_answer:?} exit={status:?} signal={:?} after={exit_after:?} alive_ports={alive_ports:?}",
        status.and_then(|s| s.signal())
    );
    for (s, t, n, e, el) in &ends {
        eprintln!("  client port {s} -> obj of shard {t}: {n} answers, ended {e:?} after {el:?}");
    }
    eprintln!("  stderr tail: {}", err.lines().rev().take(3).collect::<Vec<_>>().join(" | "));
    let st = status.expect("the server was still running 10 s after a shard panicked");
    assert_eq!(st.signal(), Some(6), "not SIGABRT: {st:?}");
    assert!(exit_after < Duration::from_secs(2), "slow exit {exit_after:?}");
    assert!(err.contains("duet probe panic"), "panic message not printed");
}

#[test]
fn duet_shard_panic_forwarded_2() {
    run(2, 0);
}

#[test]
fn duet_shard_panic_forwarded_4() {
    run(4, 3);
}

#[test]
fn duet_shard_panic_direct_3() {
    run(3, 1);
}
