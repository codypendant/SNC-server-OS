//! The Rust side of torn_flush.py: `big_flush read` with the Rust reader. Build it as an example of the crate in rust/.
use std::io::{BufRead, stdin};
use std::path::PathBuf;

fn main() {
    for dir in stdin().lock().lines() {
        let dir = PathBuf::from(dir.unwrap());
        let sb = std::fs::read(dir.join("superblock.a")).unwrap();
        let slot = [0, 4_202_496].into_iter().find(|&at| sb[at..].starts_with(b"SNCSUPR1")).unwrap();
        let (mut n, mut h) = (0u64, 0xcbf2_9ce4_8422_2325u64);
        let mut mix = |b: &[u8]| b.iter().for_each(|&x| h = (h ^ x as u64).wrapping_mul(0x100_0000_01b3));
        match snc_core::wal::scan(&dir, 0, sb[slot + 24..slot + 40].try_into().unwrap(), |r| {
            n += 1;
            mix(&r.lsn.to_le_bytes());
            mix(&(r.rec_type as u16).to_le_bytes());
            mix(&r.type_id.to_le_bytes());
            mix(&r.id.to_bytes());
            mix(&r.version.to_le_bytes());
            mix(&r.schema_ver.to_le_bytes());
            mix(r.payload);
        }) {
            Ok(s) => println!("ok {} {n} {h:016x} {}", s.next_lsn - 1, s.torn_tails),
            Err(e) => println!("refused {}", format!("{e:?}").replace('\n', " ")),
        }
    }
}
