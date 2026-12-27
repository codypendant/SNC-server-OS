//! snc_rs_server knows every flag and SNC_ variable snc_server reads, taken from the C++ source: each is accepted,
//! checked, or refused by name. One that C++ gains later fails here until Rust answers for it.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::testdir::TestDir;

const CPP: [(&str, &str); 4] = [
    ("snc_server.cpp", include_str!("../../tools/snc_server.cpp")),
    ("engine.cpp", include_str!("../../src/core/engine.cpp")),
    ("ha.h", include_str!("../../tools/ha.h")),
    ("trace.h", include_str!("../../include/snc/trace.h")),
];
/// Flags built here, with a value each accepts.
const BUILT: [(&str, Option<&str>); 12] = [
    ("--shards", Some("1")),
    ("--host", Some("127.0.0.1")),
    ("--port", Some("0")),
    ("--admin-port", Some("0")),
    ("--data-dir", Some("d")),
    ("--objects", Some("1000")),
    ("--no-mint-local", None),
    ("--no-keep", None),
    ("--sb-placement", Some("unchecked")),
    ("--space-uuid", Some("4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e")),
    ("--leases", Some("127.0.0.1:1")),
    ("--lease-authority", Some("1")),
];

/// Every `"PREFIX..."` in the C++ sources that `before` precedes.
fn literals(before: &str, prefix: &str) -> BTreeSet<String> {
    let start = format!("{before}\"{prefix}");
    CPP.iter()
        .flat_map(|(_, text)| text.match_indices(&start).map(|(i, _)| &text[i + before.len() + 1..]))
        .map(|rest| rest[..rest.find('"').unwrap()].to_string())
        .collect()
}

fn run(args: &[&str], env: Option<&str>) -> (Option<i32>, String) {
    let dir = TestDir::new("cli");
    std::fs::create_dir(dir.path()).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    c.current_dir(dir.path()).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    if let Some(name) = env {
        c.env(name, "1");
    }
    let mut c = c.spawn().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while c.try_wait().unwrap().is_none() {
        if Instant::now() > end {
            c.kill().unwrap();
            c.wait().unwrap();
            panic!("{args:?} {env:?} started");
        }
        sleep(Duration::from_millis(1));
    }
    let Output { status, stderr, .. } = c.wait_with_output().unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "{args:?} {env:?} wrote something");
    (status.code(), String::from_utf8_lossy(&stderr).into_owned())
}

#[test]
fn every_cxx_flag_is_built_or_refused_by_name() {
    let flags = literals("k == ", "--");
    assert!(flags.len() >= 73, "{} flags found in snc_server.cpp", flags.len());
    // With no lease authority named, a server whose flags are all built stops there.
    for (flag, value) in BUILT {
        assert!(flags.contains(flag), "{flag} is not a snc_server flag");
        let args: Vec<&str> = std::iter::once(flag).chain(value).collect();
        let (code, err) = run(&args, None);
        assert!(code == Some(2) && err.contains("needs a lease authority"), "{args:?}: {code:?} {err}");
    }
    for flag in flags.iter().filter(|f| BUILT.iter().all(|b| b.0 != *f)) {
        let (code, err) = run(&[flag, "1"], None);
        // A flag without a value leaves the "1" behind, which snc_server refuses too.
        let (code, err) = if err.contains("unknown flag 1") { run(&[flag], None) } else { (code, err) };
        let named = err.starts_with(&format!("snc_rs_server: {flag} is not built yet: needs "));
        assert!(code == Some(3) && named, "{flag}: {code:?} {err}");
    }
}

#[test]
fn every_cxx_variable_is_refused_by_name() {
    let name = |v: &String| v.bytes().all(|c| c == b'_' || c.is_ascii_uppercase()) && !v.starts_with("SNC_DEBUG_");
    let vars: Vec<String> = literals("", "SNC_").into_iter().filter(name).collect();
    assert!(vars.len() >= 9, "{vars:?}");
    let args = ["--shards", "1", "--data-dir", "d", "--port", "0", "--leases", "127.0.0.1:1", "--lease-authority", "1"];
    for var in vars {
        let (code, err) = run(&args, Some(&var));
        let named = err.starts_with(&format!("snc_rs_server: {var} is not built yet: needs "));
        assert!(code == Some(3) && named, "{var}: {code:?} {err}");
    }
}

#[test]
fn defaults_that_need_more_are_refused_by_name() {
    let base = ["--port", "0", "--leases", "127.0.0.1:1", "--lease-authority", "1"];
    let started = |more: &[&str]| run(&[&base[..], more].concat(), None);
    let (code, err) = started(&["--shards", "1"]);
    assert!(code == Some(3) && err.contains("without --data-dir is not built yet: needs in-memory mode"), "{err}");
    let (code, err) = started(&["--shards", "2", "--data-dir", "d"]);
    assert!(code == Some(3) && err.contains("of 2 shards") && err.contains("needs several shards"), "{err}");
    if std::thread::available_parallelism().unwrap().get() > 1 {
        let (code, err) = started(&["--data-dir", "d"]);
        assert!(code == Some(3) && err.contains("needs several shards"), "{err}");
    }
}

#[test]
fn a_started_server_says_what_it_lacks() {
    let dir = TestDir::new("cli-start");
    std::fs::create_dir(dir.path()).unwrap();
    let free = || TcpListener::bind("127.0.0.1:0").unwrap();
    let (a, b) = (free(), free());
    let [port, admin] = [&a, &b].map(|l| l.local_addr().unwrap().port());
    drop((a, b));
    let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"))
        .current_dir(dir.path())
        .args(["--shards", "1", "--leases", "127.0.0.1:1", "--lease-authority", "1", "--data-dir", "d"])
        .args(["--port", &port.to_string(), "--admin-port", &admin.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut err = BufReader::new(c.stderr.take().unwrap()).lines();
    let notice = err.any(|l| l.unwrap().contains("lease blocks are not built yet"));
    let mut answers = Vec::new();
    for verb in ["RESOURCES", "GAUGES", "AUDIT x"] {
        let s = (0..200).find_map(|_| {
            sleep(Duration::from_millis(25));
            TcpStream::connect(("127.0.0.1", admin)).ok()
        });
        let mut answer = String::new();
        if let Some(mut s) = s {
            s.write_all(format!("{verb}\n").as_bytes()).unwrap();
            s.read_to_string(&mut answer).unwrap();
        }
        answers.push((verb, answer));
    }
    c.kill().unwrap();
    c.wait().unwrap();
    assert!(notice);
    for (verb, answer) in answers {
        let name = verb.split(' ').next().unwrap();
        assert!(answer.starts_with(&format!("NO {name} is not built yet: needs ")), "{verb}: {answer}");
    }
}
