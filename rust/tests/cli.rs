//! snc_rs_server knows every flag and SNC_ variable snc_server reads, taken from the C++ source: each is accepted,
//! checked, or refused by name. One that C++ gains later fails here until Rust answers for it.

use std::collections::BTreeSet;
use std::process::{Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::recover;
use snc_core::testdir::{TestDir, free_ports, lease_flags};

const CPP: [(&str, &str); 4] = [
    ("snc_server.cpp", include_str!("../../tools/snc_server.cpp")),
    ("engine.cpp", include_str!("../../src/core/engine.cpp")),
    ("ha.h", include_str!("../../tools/ha.h")),
    ("trace.h", include_str!("../../include/snc/trace.h")),
];
/// Flags built here, with a value each accepts.
const BUILT: [(&str, Option<&str>); 71] = [
    ("--report-ms", Some("50")),
    ("--move-units", Some("on")),
    ("--move-unit-us", Some("9")),
    ("--move-unit-bytes", Some("9")),
    ("--move-window-bytes", Some("9")),
    ("--standby-reads", Some("500")),
    ("--seed-port", Some("1")),
    ("--seed-from", Some("a@127.0.0.1:1")),
    ("--rebind-authority", Some("a1:b2@4294967296 --data-dir d --lease-authority b2")),
    ("--session-ttl-s", Some("1")),
    ("--shards", Some("1")),
    ("--cpus", Some("0")),
    ("--group-commit-us", Some("50")),
    ("--checkpoint-s", Some("1")),
    ("--ckpt-pacing", Some("off")),
    ("--ckpt-target-ms", Some("0")),
    ("--ckpt-max-age-ms", Some("0")),
    ("--ckpt-walk-batch", Some("1")),
    ("--ckpt-walk-min-us", Some("1")),
    ("--ckpt-walk-max-us", Some("20")),
    ("--ckpt-walk-ceiling-us", Some("100")),
    ("--ckpt-walk-step-us", Some("60000000")),
    ("--ckpt-io", Some("dsync")),
    ("--ckpt-window", Some("64")),
    ("--ckpt-sync-tokens", Some("256")),
    ("--spin", None),
    ("--host", Some("127.0.0.1")),
    ("--port", Some("0")),
    ("--admin-port", Some("0")),
    ("--data-dir", Some("d")),
    ("--audit-dir", Some(".")),
    ("--debug-admin", None),
    ("--debug-barrier", Some("crash --debug-admin")),
    ("--admission", Some("s1")),
    ("--waiter-budget-bytes", Some("1")),
    ("--wal-buffer-budget-bytes", Some("1")),
    ("--pending-budget", Some("1")),
    ("--objects", Some("1000")),
    ("--no-mint-local", None),
    ("--no-keep", None),
    ("--io-fence-adopt", None),
    ("--sb-placement", Some("unchecked")),
    ("--space-uuid", Some("4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e")),
    ("--standby", Some("1")),
    ("--standby-host", Some("127.0.0.1")),
    ("--replica-of", Some("n@127.0.0.1:1")),
    ("--async-replica", None),
    ("--accept-acked-write-loss", None),
    ("--replica-timeout-ms", Some("0")),
    ("--replica-retain-mib", Some("1")),
    ("--catchup-mib-s", Some("0.5")),
    ("--leases", Some("127.0.0.1:1")),
    ("--witness", Some("127.0.0.1:1")),
    ("--admin-endpoint", Some("127.0.0.1:1")),
    ("--rejoin", Some("1,127.0.0.1:1,127.0.0.1:2")),
    ("--resume-single-copy", Some("1")),
    ("--adopt-role", Some("primary")),
    ("--tls-dir", Some("d --cluster-name lab")),
    ("--cluster-name", Some("lab --tls-dir d")),
    ("--lease-authority", Some("1")),
    ("--cluster", Some("127.0.0.1:7000:1")),
    ("--group", Some("1")),
    ("--member", Some("1")),
    ("--control", Some("127.0.0.1:1")),
    ("--node-id", Some("1")),
    ("--links-generation-file", Some("g")),
    ("--links-generation-min", Some("1")),
    ("--xnode-hb-ms", Some("1")),
    ("--xnode-dead-ms", Some("1")),
    ("--xnode-release-ms", Some("1")),
    ("--xnode-block-ms", Some("1")),
];

/// Variables read here, and what a wrong one is told.
const BUILT_VARS: [(&str, &str); 7] = [
    ("SNC_CKPT_IO", "SNC_CKPT_IO must be legacy or dsync"),
    ("SNC_CKPT_SYNC_TOKENS", "SNC_CKPT_SYNC_TOKENS must be 0..256"),
    ("SNC_FOLLOWUP_INTAKE", "SNC_FOLLOWUP_INTAKE must be on or off"),
    ("SNC_FOLLOWUP_WINDOW", "SNC_FOLLOWUP_WINDOW must be a number 0..1048576"),
    ("SNC_EXCHANGE_BUDGET", "SNC_EXCHANGE_BUDGET must be a number 0..16777216"),
    ("SNC_LINK_HOLD_MAX", "SNC_LINK_HOLD_MAX must be a number 0..16777216"),
    ("SNC_XNODE_ACCOUNTING", "SNC_XNODE_ACCOUNTING must be on or off"),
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
        c.env(name, "x");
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
    // With no lease authority named, a server whose flags are all built stops there, or at the certificate.
    for (flag, value) in BUILT {
        assert!(flags.contains(flag), "{flag} is not a snc_server flag");
        let args: Vec<&str> = std::iter::once(flag).chain(value.into_iter().flat_map(str::split_whitespace)).collect();
        let (code, err) = run(&args, None);
        let stops = err.contains("needs a lease authority") || err.contains("d/ca.pem: No such file");
        assert!(code == Some(2) && stops, "{args:?}: {code:?} {err}");
    }
    assert_eq!(run(&["--versions"], None).0, Some(0));
    for flag in flags.iter().filter(|f| *f != "--versions" && BUILT.iter().all(|b| b.0 != *f)) {
        let (code, err) = run(&[flag, "1"], None);
        // A flag without a value leaves the "1" behind, which snc_server refuses too.
        let (code, err) = if err.contains("unknown flag 1") { run(&[flag], None) } else { (code, err) };
        let named = err.starts_with(&format!("snc_rs_server: {flag} is not built yet: needs "));
        assert!(code == Some(3) && named, "{flag}: {code:?} {err}");
    }
}

#[test]
fn every_cxx_variable_is_read() {
    // Neither has a wrong value.
    let free = ["SNC_TRACE", "SNC_HA_KEEP"];
    let name = |v: &String| {
        let upper = v.bytes().all(|c| c == b'_' || c.is_ascii_uppercase());
        upper && !v.starts_with("SNC_DEBUG_") && !free.contains(&v.as_str())
    };
    let vars: Vec<String> = literals("", "SNC_").into_iter().filter(name).collect();
    assert!(vars.len() >= 7, "{vars:?}");
    let args = ["--shards", "1", "--data-dir", "d", "--port", "0", "--leases", "127.0.0.1:1", "--lease-authority", "1"];
    for var in vars {
        let (code, err) = run(&args, Some(&var));
        let Some((_, why)) = BUILT_VARS.iter().find(|v| v.0 == var) else { panic!("{var} is not read") };
        assert!(code == Some(2) && err.starts_with(&format!("snc_server: refused: {why}")), "{var}: {code:?} {err}");
    }
}

#[test]
fn a_data_dir_ending_in_a_dot_starts() {
    let dir = TestDir::new("cli-start");
    std::fs::create_dir(dir.path()).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"))
        .current_dir(dir.path())
        .args(["--shards", "1", "--data-dir", "a/b/.", "--port", &free_ports(1).to_string()])
        .args(lease_flags())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let made = (0..200).any(|_| {
        sleep(Duration::from_millis(25));
        dir.path().join("a/b/superblock.b").is_file()
    });
    c.kill().unwrap();
    c.wait().unwrap();
    assert!(made);
}

#[test]
fn a_relative_name_without_a_parent_is_a_directory_too() {
    let d = TestDir::new("relative");
    std::fs::create_dir(d.path()).unwrap();
    // The admin port is taken, so the server ends once it has opened the directory.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let mut server = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    server
        .current_dir(d.path())
        .args(["--shards", "1", "--port", "0", "--admin-port", &port, "--data-dir", "space"])
        .args(lease_flags());
    assert!(!server.status().unwrap().success());
    assert!(recover(&d.path().join("space")).is_ok());
}
