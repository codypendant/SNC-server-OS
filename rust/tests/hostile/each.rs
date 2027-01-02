//! How inputs are made and run.

#![allow(dead_code)]

use std::any::Any;
use std::fs;
use std::io::{Write, stderr};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use super::rng::{Rng, seed};

/// No input may take a reader longer.
pub const LIMIT: Duration = Duration::from_secs(10);
/// Nor may this process ever hold more.
pub const MEMORY_KB: u64 = 1 << 20;

fn inputs() -> u64 {
    std::env::var("SNC_INPUTS").map_or(20_000, |n| n.parse().unwrap())
}

/// Ends the process, and with it the other workers. The harness would keep what `eprintln` says to itself.
fn failed(what: &str, why: &(dyn Any + Send)) -> ! {
    let why = why.downcast_ref::<String>().map(String::as_str).or(why.downcast_ref::<&str>().copied());
    let name = thread::current().name().unwrap_or_default().to_string();
    let _ = writeln!(stderr(), "{name}: {what} of seed {}: {}", seed(), why.unwrap_or_default());
    std::process::exit(1);
}

/// Calls `f` of each worker's own `make(worker)` for every input, with a source of chance that only its number and the
/// seed decide.
pub fn each<W>(make: impl Fn(u64) -> W + Sync, f: impl Fn(&mut W, u64, &mut Rng) + Sync) {
    each_in(LIMIT, make, f);
}

pub fn each_in<W>(limit: Duration, make: impl Fn(u64) -> W + Sync, f: impl Fn(&mut W, u64, &mut Rng) + Sync) {
    let workers = thread::available_parallelism().map_or(1, |n| n.get() as u64);
    let began: Vec<_> = (0..workers).map(|_| AtomicU64::new(u64::MAX)).collect();
    let (t0, n, left) = (Instant::now(), inputs(), AtomicU64::new(workers));
    let test = thread::current().name().unwrap_or_default().to_string();
    thread::scope(|t| {
        for w in 0..workers {
            let (make, f, began, left) = (&make, &f, &began[w as usize], &left);
            thread::Builder::new()
                .name(test.clone())
                .spawn_scoped(t, move || {
                    let mut own =
                        catch_unwind(AssertUnwindSafe(|| make(w))).unwrap_or_else(|e| failed("the start", &*e));
                    for i in (w..n).step_by(workers as usize) {
                        began.store(t0.elapsed().as_millis() as u64, Relaxed);
                        let mut rng = Rng(Rng(seed() ^ i.wrapping_mul(0x9E37_79B9)).next());
                        if let Err(e) = catch_unwind(AssertUnwindSafe(|| {
                            let begun = Instant::now();
                            f(&mut own, i, &mut rng);
                            assert!(begun.elapsed() <= limit, "it took {:?}", begun.elapsed());
                        })) {
                            failed(&format!("input {i}"), &*e);
                        }
                    }
                    began.store(u64::MAX, Relaxed);
                    left.fetch_sub(1, Relaxed);
                })
                .unwrap();
        }
        // For one that never comes back.
        while left.load(Relaxed) > 0 {
            thread::sleep(Duration::from_millis(5));
            let now = t0.elapsed().as_millis() as u64;
            if let Some(w) = began.iter().position(|b| now > b.load(Relaxed).saturating_add(limit.as_millis() as u64)) {
                failed(&format!("worker {w} of {workers}"), &format!("an input took more than {limit:?}"));
            }
        }
    });
    let most = high_water("self");
    assert!(most < MEMORY_KB, "{most} KiB of memory");
    println!("{n} inputs in {:?}, at most {most} KiB", t0.elapsed());
}

/// The most memory that a process ever held, in KiB.
pub fn high_water(pid: &str) -> u64 {
    let s = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let line = s.lines().find_map(|l| l.strip_prefix("VmHWM:")).unwrap();
    line.trim().trim_end_matches(" kB").parse().unwrap()
}

/// A value that is not far from the one there, or any.
pub fn near(v: u64, rng: &mut Rng) -> u64 {
    match rng.below(4) {
        0 => rng.next(),
        1 => v ^ 1 << rng.below(64),
        2 => [0, 1, u64::MAX, i64::MAX as u64, 1 << 32][rng.below(5) as usize],
        _ => v.wrapping_add(rng.below(9)).wrapping_sub(4),
    }
}

/// Changes at least one of a few bytes in `b[from..to]`, and says where.
pub fn scar(b: &mut [u8], (from, to): (usize, usize), rng: &mut Rng) -> usize {
    let at = from + rng.below((to - from) as u64) as usize;
    b[at] ^= 1 + rng.below(255) as u8;
    for x in b[at + 1..to].iter_mut().take(rng.below(12) as usize) {
        *x = rng.next() as u8;
    }
    at
}
