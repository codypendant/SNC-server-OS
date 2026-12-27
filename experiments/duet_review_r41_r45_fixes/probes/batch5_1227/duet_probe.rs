//! DUET PROBE (not for commit): damaged logs, read by Rust (no window, 2 MiB window, 1 GiB window) and C++ xengine.
//! SNC_CXX_XENGINE=... cargo test --release --test duet_probe -- --ignored --nocapture --test-threads=1

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::crc32c;
use snc_core::account::*;
use snc_core::testdir::{TestDir, leases};
use snc_core::wal::{self, BLOCK};
use snc_core::{Durability, ExecOptions, Shard, init, recover};

const FRAME: usize = 72;

fn frame_at(b: &[u8], at: usize) -> Option<(u64, u64)> {
    if at + FRAME > b.len() {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes(b[at + o..at + o + 4].try_into().unwrap());
    let ok = u32_at(4) as usize == FRAME
        && u16::from_le_bytes(b[at + 16..at + 18].try_into().unwrap()) == 6
        && u32_at(52) == 16
        && crc32c(&b[at + 4..at + FRAME]) == u32_at(0);
    ok.then(|| {
        (u64::from_le_bytes(b[at + 8..at + 16].try_into().unwrap()), u64::from_le_bytes(b[at + 56..at + 64].try_into().unwrap()))
    })
}

/// (offset, first, last) of every frame.
fn frames(b: &[u8]) -> Vec<(usize, u64, u64)> {
    (BLOCK..b.len()).step_by(8).filter_map(|at| frame_at(b, at).map(|(f, l)| (at, f, l))).collect()
}

fn outcome_rust(dir: &Path, window: Option<usize>) -> String {
    // SAFETY: tests run with --test-threads=1.
    unsafe {
        match window {
            Some(w) => std::env::set_var("SNC_DUET_WINDOW", w.to_string()),
            None => std::env::remove_var("SNC_DUET_WINDOW"),
        }
    }
    let r = match recover(dir) {
        Ok((_, ends, _)) => format!("start@{}", ends[0].next_lsn - 1),
        Err(e) => {
            let m = format!("{e:?}");
            if m.contains("acknowledged WAL records missing") {
                "REFUSE(frame)".into()
            } else if m.contains("valid record at offset") {
                "REFUSE(window)".into()
            } else {
                format!("REFUSE({})", &m[..m.len().min(60)])
            }
        }
    };
    unsafe { std::env::remove_var("SNC_DUET_WINDOW") };
    r
}

fn outcome_cxx(dir: &Path) -> String {
    let bin = std::env::var("SNC_CXX_XENGINE").expect("SNC_CXX_XENGINE");
    let out = Command::new(bin).arg("read").arg(dir).output().unwrap();
    if out.status.success() {
        let s = String::from_utf8(out.stdout).unwrap();
        let last = s.lines().filter(|l| l.starts_with("rec ")).last().map(|l| l.split(' ').nth(1).unwrap().to_string());
        format!("start@{}", last.unwrap_or("0".into()))
    } else {
        let e = String::from_utf8_lossy(&out.stderr).to_string();
        if e.contains("acknowledged WAL records missing") { "REFUSE(frame)".into() } else { format!("REFUSE({})", e.trim()) }
    }
}

fn applied() -> ExecOptions {
    ExecOptions { durability: Durability::Applied, ..Default::default() }
}

struct Built {
    d: TestDir,
    seg: PathBuf,
    img: Vec<u8>,
    /// Highest acknowledged (durable, waited) LSN.
    acked: u64,
}

/// `plan`: a list of flushes; each is (applied deposits, then a durable deposit waited for in the same flush).
fn build(name: &str, plan: &[usize]) -> Built {
    let d = TestDir::new(name);
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open(d.path(), &leases()).unwrap();
    let made = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
    let id = s.wait(made).id;
    let mut acked = 0;
    for &n in plan {
        for _ in 0..n {
            let p = s.execute(id, OP_DEPOSIT, &amount_args(1, 1), applied());
            let _ = s.ready(p).unwrap();
        }
        let p = s.execute(id, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default());
        let r = s.wait(p);
        acked = acked.max(r.version); // LSN 1 is the create; version v is LSN v here
    }
    drop(s);
    let segs = wal::segments(d.path(), 0).unwrap();
    let seg = wal::stream_dir(d.path(), 0).join(format!("{:016x}.wal", segs[segs.len() - 1]));
    assert_eq!(segs.len(), 1, "one segment expected: {segs:?}");
    let img = fs::read(&seg).unwrap();
    Built { d, seg, img, acked }
}

fn row(b: &Built, case: &str, bytes: &[u8]) -> String {
    fs::write(&b.seg, bytes).unwrap();
    let r0 = outcome_rust(b.d.path(), None);
    let r2 = outcome_rust(b.d.path(), Some(2 << 20));
    let r1g = outcome_rust(b.d.path(), Some(1 << 30));
    let c = outcome_cxx(b.d.path());
    fs::write(&b.seg, &b.img).unwrap();
    let line = format!("| {case} | acked<= {} | {r0} | {r2} | {r1g} | {c} |", b.acked);
    println!("{line}");
    line
}

fn zero(img: &[u8], from: usize, len: usize) -> Vec<u8> {
    let mut b = img.to_vec();
    b[from..from + len].fill(0);
    b
}

fn flip(img: &[u8], at: usize) -> Vec<u8> {
    let mut b = img.to_vec();
    b[at] ^= 0x10;
    b
}

#[test]
#[ignore]
fn damage_table() {
    let mut out = vec!["| case | acked | Rust no window | Rust 2 MiB | Rust 1 GiB | C++ xengine |".to_string()];
    // A: one 5.9 MiB flush that ends with an acknowledged record, then nothing. Then the same flush "in flight"
    // (its acknowledged tail cut off: the last record removed by zeroing the closing frame and the last block).
    {
        let b = build("dA", &[24_000]);
        let fr = frames(&b.img);
        println!("A frames: {:?}", fr.iter().map(|f| (f.0, f.1, f.2)).collect::<Vec<_>>());
        let (open, close) = (fr[fr.len() - 2].0, fr[fr.len() - 1].0);
        out.push(row(&b, "A0 clean: 5.9 MiB last flush, acked", &b.img));
        for (label, at) in [("start+4K", open + BLOCK), ("start+8K", open + 2 * BLOCK), ("middle", (open + close) / 2 / BLOCK * BLOCK), ("end-1MiB", (close - (1 << 20)) / BLOCK * BLOCK)] {
            out.push(row(&b, &format!("A1 last acked flush, block zeroed at {label}"), &zero(&b.img, at, BLOCK)));
            out.push(row(&b, &format!("A2 last acked flush, bit flip at {label}+100"), &flip(&b.img, at + 100)));
        }
        // Torn in-flight: the same flush with its closing frame's block never written (crash): nothing acked in it.
        let cb = close / BLOCK * BLOCK;
        for (label, at) in [("start+4K", open + BLOCK), ("middle", (open + close) / 2 / BLOCK * BLOCK), ("end-1MiB", (close - (1 << 20)) / BLOCK * BLOCK)] {
            let mut t = zero(&b.img, cb, b.img.len() - cb);
            t[at..at + BLOCK].fill(0);
            out.push(row(&b, &format!("A3 torn in flight (close block lost) + block lost at {label} [crash only]"), &t));
        }
    }
    // B: small acked flush, then 5.9 MiB acked flush (second to last), then a small acked last flush.
    {
        let b = build("dB", &[0, 24_000, 0]);
        let fr = frames(&b.img);
        println!("B frames: {:?}", fr);
        let n = fr.len();
        let (bo, bc) = (fr[n - 4].0, fr[n - 3].0); // big flush open, close
        let (lo, lc) = (fr[n - 2].0, fr[n - 1].0); // last flush open, close
        out.push(row(&b, "B0 clean", &b.img));
        out.push(row(&b, "B1 big 2nd-to-last flush: closing frame damaged", &flip(&b.img, bc + 20)));
        out.push(row(&b, "B2 big 2nd-to-last flush: record damaged at start+4K", &flip(&b.img, bo + BLOCK + 100)));
        out.push(row(&b, "B3 B2 + last flush's both frames damaged", &flip(&flip(&flip(&b.img, bo + BLOCK + 100), lo + 20), lc + 20)));
        out.push(row(&b, "B4 B2 at end-1MiB + last flush's frames damaged", &flip(&flip(&flip(&b.img, bc - (1 << 20)), lo + 20), lc + 20)));
        out.push(row(&b, "B5 lost middle flush (big flush zeroed whole)", &zero(&b.img, bo / BLOCK * BLOCK, (bc + FRAME).div_ceil(BLOCK) * BLOCK - bo / BLOCK * BLOCK)));
        out.push(row(&b, "B6 last flush's closing frame damaged", &flip(&b.img, lc + 20)));
    }
    // C: three medium flushes (3 MiB each, acked), then a small one: damaged frame with valid records 2-10 MiB later.
    {
        let b = build("dC", &[12_000, 12_000, 12_000, 0]);
        let fr = frames(&b.img);
        println!("C frames: {:?}", fr);
        let n = fr.len();
        let (o1, _c1) = (fr[n - 8].0, fr[n - 7].0);
        out.push(row(&b, "C0 clean", &b.img));
        out.push(row(&b, "C1 record damaged in 1st 3MiB flush; all later frames intact", &flip(&b.img, o1 + BLOCK + 100)));
        let mut all = flip(&b.img, o1 + BLOCK + 100);
        for f in &fr[n - 6..] {
            all = flip(&all, f.0 + 20);
        }
        out.push(row(&b, "C2 C1 + every later frame damaged (records 3-9 MiB on)", &all));
        let mut opens = flip(&b.img, o1 + BLOCK + 100);
        for f in fr[n - 6..].iter().step_by(2) {
            opens = flip(&opens, f.0 + 20);
        }
        out.push(row(&b, "C3 C1 + every later OPENING frame damaged", &opens));
    }
    fs::write("/tmp/duet772/out/probes/damage_table.md", out.join("\n") + "\n").unwrap();
}
