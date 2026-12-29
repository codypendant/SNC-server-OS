//! Duet 834 probe: read_log.rs at the PR head, plus the dropped-group hole. Dirs on stdin; stream from argv[1] (default 0).
use std::io::{BufRead, stdin};
use std::path::PathBuf;

fn main() {
    let stream: u16 = std::env::args().nth(1).map_or(0, |s| s.parse().unwrap());
    for dir in stdin().lock().lines() {
        let dir = PathBuf::from(dir.unwrap());
        let sb = std::fs::read(dir.join("superblock.a")).unwrap();
        let slot = [0, 4_202_496].into_iter().find(|&at| sb[at..].starts_with(b"SNCSUPR1")).unwrap();
        let (mut n, mut h) = (0u64, 0xcbf2_9ce4_8422_2325u64);
        let (mut open, mut grouped) = (false, 0u64);
        let mut mix = |b: &[u8]| b.iter().for_each(|&x| h = (h ^ x as u64).wrapping_mul(0x100_0000_01b3));
        match snc_core::wal::scan(&dir, stream, sb[slot + 24..slot + 40].try_into().unwrap(), |r| {
            n += 1;
            open = r.group_next;
            grouped += r.group_next as u64;
            mix(&r.lsn.to_le_bytes());
            mix(&(r.rec_type as u16).to_le_bytes());
            mix(&r.type_id.to_le_bytes());
            mix(&r.id.to_bytes());
            mix(&r.version.to_le_bytes());
            mix(&r.schema_ver.to_le_bytes());
            mix(r.payload);
        }) {
            Ok(s) => println!("ok {} {n} {h:016x} {} hole={} open={open} grouped={grouped}", s.next_lsn - 1, s.torn_tails, s.hole),
            Err(e) => println!("refused {}", format!("{e:?}").replace('\n', " ")),
        }
    }
}
