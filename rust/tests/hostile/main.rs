//! Damaged and hostile bytes for every reader of a file or a socket (docs/RUST_DEFAULT_PLAN.md 3.3). Each input is made
//! from a real one, and what the reader must do with it is known before it runs. SNC_INPUTS is the number for each
//! reader, SNC_SEED where they begin.

#[path = "../common/mod.rs"]
mod common;

mod admin;
mod checkpoint;
mod client;
mod each;
mod exchange;
mod links;
mod log;
mod placement;
mod plane;
mod replication;
mod replies;
mod seed;
mod server;
mod superblock;
mod witness;

use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use common::rng;
use each::{LIMIT, MEMORY_KB, each, high_water, near, scar};
use snc_core::testdir::TestDir;

/// A worker's directory, in memory.
fn scratch(tag: &str, w: u64) -> TestDir {
    TestDir::at(PathBuf::from(format!("/dev/shm/snc-rs-{tag}-{}-{w}", std::process::id())))
}

fn judge<T: PartialEq + Debug, E: Debug>(what: &dyn Debug, want: &Option<T>, got: Result<T, E>) {
    match (want, got) {
        (None, Err(_)) => {}
        (Some(w), Ok(g)) if *w == g => {}
        (w, g) => panic!("{what:?}: {g:?}, not {w:?}"),
    }
}

fn put<const N: usize>(b: &mut [u8], at: usize, v: [u8; N]) {
    b[at..at + N].copy_from_slice(&v);
}

fn write(p: &Path, b: &[u8]) {
    fs::write(p, b).unwrap();
}

/// `each` ends the process, so this runs in one of its own.
#[test]
#[ignore = "for an_input_that_takes_too_long_is_noticed"]
fn one_takes_too_long() {
    let slow: u64 = std::env::var("SLOW").unwrap().parse().unwrap();
    each::each_in(
        Duration::from_millis(500),
        |_| (),
        |(), i, _| sleep(Duration::from_millis(if i == slow { 502 } else { 1 })),
    );
}

/// Also by less than the watchdog looks, and the last one.
#[test]
fn an_input_that_takes_too_long_is_noticed() {
    for (slow, fails) in [(3, true), (39, true), (40, false)].repeat(3) {
        let said = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "one_takes_too_long", "--ignored"])
            .envs([("SLOW", slow.to_string()), ("SNC_INPUTS", "40".into())])
            .output()
            .unwrap();
        assert_eq!(said.status.success(), !fails, "{slow}: {said:?}");
    }
}
