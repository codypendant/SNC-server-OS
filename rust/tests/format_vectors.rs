//! The shared byte vectors (docs/formats/, tests/vectors/), for what this engine reads today.

mod common;

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::FileExt;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use common::crc32c;
use snc_core::testdir::{TestDir, lease_flags, leases};
use snc_core::wal::{self, BLOCK, RecType};
use snc_core::{ObjectId, OpenError, init_with, open_history, read_history, recover};

const SLOT_1: u64 = 4_202_496;
const FILE: u64 = 2 * SLOT_1;

fn vectors(name: &str) -> Vec<(String, Vec<u8>)> {
    let text = fs::read_to_string(format!("{}/../tests/vectors/{name}.hex", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for line in text.lines() {
        match line.strip_prefix("# ") {
            Some(label) => out.push((label.into(), Vec::new())),
            None => {
                let bytes = (0..line.len()).step_by(2).map(|i| u8::from_str_radix(&line[i..i + 2], 16).unwrap());
                out.last_mut().unwrap().1.extend(bytes);
            }
        }
    }
    out
}

fn vector(file: &str, label: &str) -> Vec<u8> {
    vectors(file).into_iter().find(|(l, _)| l.starts_with(label)).unwrap_or_else(|| panic!("no {label}")).1
}

/// A one-shard space without a checkpoint whose only segment is `segment`.
fn space(tag: &str, superblock: &[u8], segment: &[u8]) -> TestDir {
    let dir = TestDir::new(tag);
    fs::create_dir_all(wal::stream_dir(dir.path(), 0)).unwrap();
    fill(&dir, superblock, segment);
    dir
}

fn fill(dir: &TestDir, superblock: &[u8], segment: &[u8]) {
    for name in ["superblock.a", "superblock.b"] {
        let f = fs::OpenOptions::new().write(true).create(true).truncate(false).open(dir.path().join(name)).unwrap();
        f.set_len(FILE).unwrap();
        f.write_all_at(&[0; 8192], 0).unwrap();
        f.write_all_at(superblock, SLOT_1).unwrap();
    }
    fs::write(wal::stream_dir(dir.path(), 0).join("0000000000000001.wal"), segment).unwrap();
}

fn plain_superblock() -> Vec<u8> {
    vector("superblock", "slot 1, generation 1")
}

#[test]
fn object_ids() {
    let v = vectors("object_id");
    assert_eq!(v.len(), 18);
    for id in v.chunks(3) {
        let text = std::str::from_utf8(&id[1].1).unwrap();
        let parsed: ObjectId = text.parse().unwrap();
        assert_eq!(parsed.to_bytes().as_slice(), id[0].1);
        assert_eq!(ObjectId::from_bytes(&id[0].1).to_string(), text);
    }
}

#[test]
fn superblock_and_wal() {
    let dir = space("vec-plain", &plain_superblock(), &vector("wal_plain", ""));
    let (objects, end, sb) = recover(dir.path()).unwrap();
    assert_eq!((end[0].next_lsn, end[0].torn_tails), (5, 0));
    assert_eq!((sb.generation, sb.next_lease, sb.active_ckpt), (1, 2, 0));
    assert_eq!(sb.uuid, std::array::from_fn(|i| 0x10 + i as u8));

    let mut seen = Vec::new();
    let mut last = HashMap::new();
    wal::scan(dir.path(), 0, &sb.uuid, |r| {
        seen.push((r.lsn, r.rec_type, r.version));
        last.insert(r.id, r.payload.to_vec());
        let mut again = vec![0; wal::record_size(r.payload.len())];
        wal::encode(r, &mut again);
        assert_eq!(wal::decode(&again).unwrap().0, *r);
        let segment = vector("wal_plain", "");
        assert!(segment.windows(again.len()).any(|w| w == again), "LSN {} is encoded differently", r.lsn);
    })
    .unwrap();
    use RecType::*;
    assert_eq!(seen, [(1, Create, 1), (2, Create, 1), (3, Update, 2), (4, Delete, 2)]);
    let [(id, o)] = objects.iter().collect::<Vec<_>>()[..] else { panic!("one account is live") };
    assert_eq!((id.to_string().as_str(), o.version), ("0100000000000001-0000000000000001", 2));
    assert_eq!(o.payload, last[id]);
    assert_eq!(o.payload[..8], 5100i64.to_le_bytes());
}

#[test]
fn torn_group_ends_the_log() {
    let dir = space("vec-torn", &plain_superblock(), &vector("wal_torn", ""));
    let (objects, end, _) = recover(dir.path()).unwrap();
    assert_eq!((objects.len(), end[0].next_lsn), (2, 4));
}

/// What this engine does not read yet is refused, never read as something else.
#[test]
fn unsupported_is_refused() {
    let dir = space("vec-ckpt", &vector("superblock", "slot 1 (offset"), &vector("wal_plain", ""));
    assert!(matches!(recover(dir.path()), Err(OpenError::Unsupported(_))));
}

/// The first two records of the first flush are a group, the third is not.
#[test]
fn a_group() {
    let wal = vector("wal", "wal/s000");
    let mut at = BLOCK + 72;
    for (lsn, group_next) in [(5, true), (6, false), (7, false)] {
        let (r, len) = wal::decode(&wal[at..]).unwrap();
        assert_eq!((r.lsn, r.group_next), (lsn, group_next));
        let mut again = vec![0; len];
        wal::encode(&r, &mut again);
        assert_eq!(again, wal[at..at + len]);
        at += len;
    }
}

/// Kept as it is while it answers for every dropped group, else written again as C++ writes it.
#[test]
fn history() {
    let (dir, bytes) = (TestDir::new("vec-history"), vector("small_files", "history"));
    fs::create_dir(dir.path()).unwrap();
    let file = dir.path().join("history");
    let open = |ends: &[_]| open_history(dir.path(), read_history(dir.path()).unwrap(), false, ends).unwrap();
    fs::write(&file, &bytes).unwrap();
    open(&[(4, 5), (0, 1)]);
    assert_eq!(fs::read(&file).unwrap(), bytes);
    let forked =
        || fs::read(&file).unwrap()[32..48].as_chunks().0.iter().map(|l| u64::from_le_bytes(*l)).collect::<Vec<_>>();
    open(&[(0, 9), (7, 8)]); // the first log no longer goes back to LSN 4
    assert_eq!(forked(), [4, 7]);
    open(&[(0, 4), (7, 8)]); // or gives it out again
    assert_eq!(forked(), [0, 7]);
    open(&[(0, 4)]); // or is gone
    assert_eq!(forked(), [0, 0]);
    fs::write(&file, &bytes).unwrap();
    open(&[(5, 6), (0, 1)]);
    let mut new = fs::read(&file).unwrap();
    assert_ne!(new[8..24], bytes[8..24]);
    let crc = crc32c(&new[..new.len() - 4]).to_le_bytes();
    assert_eq!(new[new.len() - 4..], crc);
    new[8..24].copy_from_slice(&bytes[8..24]);
    assert_eq!(new[32], 5);
    new[32] = 4;
    assert_eq!(new[..new.len() - 4], bytes[..bytes.len() - 4]);
}

#[test]
fn any_damaged_byte_is_noticed() {
    let sb = plain_superblock();
    let wal = vector("wal_plain", "");
    for at in [0, 9, 13, 16, 24, 40, 80, 100, 8191] {
        let mut bad = sb.clone();
        bad[at] ^= 1;
        assert!(recover(space("vec-sb", &bad, &wal).path()).is_err(), "superblock byte {at}");
    }
    let whole = BLOCK + 72..BLOCK + 72 + 2 * 256;
    for at in (0..48).chain(whole.step_by(7)) {
        let mut bad = wal.clone();
        bad[at] ^= 1;
        assert!(recover(space("vec-wal", &sb, &bad).path()).is_err(), "WAL byte {at}");
    }
}

/// Requests whose answers do not depend on the shard count or on what ran before, sent to
/// `snc_rs_server` on the same space: byte for byte what `snc_server` answered.
#[test]
fn client_answers() {
    let dir = TestDir::new("vec-client");
    init_with(dir.path(), &leases(), true).unwrap(); // superblock files with their blocks allocated
    let flags = lease_flags();
    // The vector minted from a counter, which AD-1 refuses: give it the lease block [2^32, 2^32 + 1) of this authority.
    let mut sb = plain_superblock();
    let authority = u64::from_str_radix(&flags[3], 16).unwrap();
    for (at, v) in [(40, 1u64 << 32), (64, 1 << 32), (72, (1 << 32) + 1), (80, authority)] {
        sb[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    sb[12..16].fill(0);
    let crc = crc32c(&sb);
    sb[12..16].copy_from_slice(&crc.to_le_bytes());
    fill(&dir, &sb, &vector("wal_plain", ""));
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut server = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"))
        .args(["--shards", "1", "--port", &port.to_string(), "--sb-placement", "unchecked", "--data-dir"])
        .arg(dir.path())
        .args(flags)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let conn = (0..400).find_map(|_| {
        sleep(Duration::from_millis(25));
        TcpStream::connect(("127.0.0.1", port)).ok()
    });
    let answers = conn.map(|mut s| {
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        ["EXEC, unknown op", "EXEC, no such object", "unknown kind"].map(|name| {
            let want = vector("client", &format!("{name}: response"));
            let mut got = vec![0; want.len()];
            let r = s.write_all(&vector("client", &format!("{name}: request"))).and_then(|()| s.read_exact(&mut got));
            (name, r.map(|()| got).ok(), want)
        })
    });
    let _ = server.kill();
    let _ = server.wait();
    for (name, got, want) in answers.expect("server did not start") {
        assert_eq!(got, Some(want), "{name}");
    }
}
