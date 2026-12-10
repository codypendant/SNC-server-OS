//! WAL commit pattern (block-aligned O_DIRECT write, then fdatasync, sequential) on a 64 MiB segment made three
//! ways: sparse (ftruncate, what the writer does), fallocate (unwritten extents), zero-filled (written and synced).
//! Usage: cargo run --release --example segment_bench -- DIR [COMMIT_BYTES] [REPS]

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;
use std::time::Instant;

const SEGMENT: u64 = 64 << 20;
#[cfg(target_arch = "x86_64")]
const O_DIRECT: i32 = 0o40000;
#[cfg(target_arch = "aarch64")]
const O_DIRECT: i32 = 0o200000;

fn make(path: &Path, mode: &str) -> f64 {
    let _ = fs::remove_file(path);
    let t = Instant::now();
    match mode {
        "sparse" => File::create(path).unwrap().set_len(SEGMENT).unwrap(),
        "fallocate" => {
            assert!(Command::new("fallocate").arg("-l").arg(SEGMENT.to_string()).arg(path).status().unwrap().success())
        }
        _ => {
            let mut f = File::create(path).unwrap();
            let zeros = vec![0u8; 1 << 20];
            for _ in 0..SEGMENT >> 20 {
                f.write_all(&zeros).unwrap();
            }
            f.sync_all().unwrap();
        }
    }
    File::open(path.parent().unwrap()).unwrap().sync_all().unwrap();
    t.elapsed().as_secs_f64() * 1e3
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = Path::new(&args[1]);
    let commit: usize = args.get(2).map_or(4096, |s| s.parse().unwrap());
    let reps: usize = args.get(3).map_or(3, |s| s.parse().unwrap());
    let path = dir.join("segment_bench.wal");
    let mut raw = vec![0xA5u8; commit + 4096];
    let at = raw.as_ptr().align_offset(4096);
    let buf = &mut raw[at..at + commit];
    let n = (SEGMENT as usize - 4096) / commit;
    println!("mode,rep,create_ms,commits,commits_per_s,p50_us,p99_us,max_us");
    for rep in 0..reps {
        for mode in ["sparse", "fallocate", "zeroed"] {
            let create_ms = make(&path, mode);
            let f = OpenOptions::new().read(true).write(true).custom_flags(O_DIRECT).open(&path).unwrap();
            let mut lat = Vec::with_capacity(n);
            let t = Instant::now();
            for i in 0..n {
                buf[0] = i as u8;
                let s = Instant::now();
                f.write_all_at(buf, 4096 + (i * commit) as u64).unwrap();
                f.sync_data().unwrap();
                lat.push(s.elapsed().as_nanos() as u64);
            }
            let secs = t.elapsed().as_secs_f64();
            lat.sort_unstable();
            let q = |p: f64| lat[((n as f64 * p) as usize).min(n - 1)] / 1000;
            println!(
                "{mode},{rep},{create_ms:.1},{n},{:.0},{},{},{}",
                n as f64 / secs,
                q(0.5),
                q(0.99),
                lat[n - 1] / 1000
            );
        }
    }
    let _ = fs::remove_file(&path);
}
