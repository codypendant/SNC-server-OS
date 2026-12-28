//! The Rust side of torn_flush.py: `big_flush read` with the Rust reader. Build it as an example of the crate in rust/.
use std::io::{BufRead, stdin};
use std::path::PathBuf;

fn main() {
    for dir in stdin().lock().lines() {
        let dir = PathBuf::from(dir.unwrap());
        let sb = std::fs::read(dir.join("superblock.a")).unwrap();
        let slot = [0, 4_202_496].into_iter().find(|&at| sb[at..].starts_with(b"SNCSUPR1")).unwrap();
        let mut n = 0u64;
        match snc_core::wal::scan(&dir, 0, sb[slot + 24..slot + 40].try_into().unwrap(), |_| n += 1) {
            Ok(s) => println!("ok {} {n} {}", s.next_lsn - 1, s.torn_tails),
            Err(e) => println!("refused {}", format!("{e:?}").replace('\n', " ")),
        }
    }
}
