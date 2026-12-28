//! A client's e-mail address read as a log record (AFR-R-66). Copy to rust/tests/ and run there with
//! SNC_CXX_XENGINE=.../xengine cargo test --release --test padding_jump -- --nocapture
mod common;

use std::fs;
use std::process::Command;

use snc_core::account::*;
use snc_core::testdir::{TestDir, leases};
use snc_core::wal::{self, BLOCK, RecType, Record, encode};
use snc_core::{Shard, init, recover};

#[test]
fn padding_jump() {
    for known_type in [true, false] {
        let d = TestDir::new("jump");
        init(d.path(), &leases()).unwrap();
        let mut s = Shard::open(d.path(), &leases()).unwrap();
        let ids: Vec<_> = (0..30)
            .map(|_| {
                let p = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
                s.wait(p).id
            })
            .collect();
        let victim = ids[29]; // acknowledged, another client's
        // One more flush, LSN 31 to 69: deletes, whose size puts a record's end on a sector boundary, creates, and one
        // create whose address is a whole record with the LSN that is next where the first sectors end.
        for &id in &ids[..29] {
            let _ = s.delete(id, Default::default());
        }
        for i in 0..9 {
            let _ = s.create(TYPE_ID, &create_args(i, 1, b"a@b", b"n"));
        }
        let mut forged = vec![0; 56];
        let r = Record {
            lsn: 48,
            rec_type: RecType::Delete,
            type_id: TYPE_ID,
            id: victim,
            version: u64::MAX,
            schema_ver: 1,
            group_next: false,
            payload: &[],
        };
        encode(&r, &mut forged);
        if !known_type {
            forged[16] = 9;
            let crc = common::crc32c(&forged[4..]);
            forged[..4].copy_from_slice(&crc.to_le_bytes());
        }
        let _ = s.create(TYPE_ID, &create_args(1, 1, &forged, b"n"));
        s.commit();
        drop(s);

        let seg = wal::stream_dir(d.path(), 0).join("0000000000000001.wal");
        let mut b = fs::read(&seg).unwrap();
        let at = (BLOCK..b.len()).step_by(BLOCK).find(|&at| b[at..].starts_with(&forged)).expect("at a block's start");
        b[at - BLOCK + 1024..at].fill(0); // sectors 2 to 7 of the flush's first block did not reach the disk
        fs::write(&seg, &b).unwrap();

        println!("forged record, {} type; the log ends before LSN 48", if known_type { "known" } else { "unknown" });
        match recover(d.path()) {
            Ok((o, end, _)) => {
                println!("  Rust starts, next LSN {}, the victim is there: {}", end[0].next_lsn, o.contains_key(&victim))
            }
            Err(e) => println!("  Rust refuses: {}", format!("{e:?}").split(".wal: ").last().unwrap()),
        }
        let out = Command::new(std::env::var("SNC_CXX_XENGINE").unwrap()).arg("read").arg(d.path()).output().unwrap();
        println!("  C++: {}", String::from_utf8_lossy(&out.stdout).lines().last().unwrap_or("refuses"));
    }
}
