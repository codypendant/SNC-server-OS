//! Both engines claim the same format 3: each reads the other's superblock and WAL to the
//! same records, and each refuses the other's log with a lost middle flush.
//!
//! Needs the C++ helper (tests/xengine.cpp): SNC_CXX_XENGINE=/path/to/xengine cargo test -- --ignored

mod common;

use std::fs::{self, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use common::{Rng, account_records, images, log};
use snc_core::account::*;
use snc_core::cluster::{self, Map};
use snc_core::placement::Placement;
use snc_core::testdir::{TestDir, leases};
use snc_core::wal::{self, BLOCK, RecType, Writer, record_size};
use snc_core::{ExecOptions, ObjectId, Shard, init, init_with, recover};

/// A child's copies of our descriptors, shard locks included, are released only when it returns from
/// exec, after spawn has returned to us (deferred fput), so a lock taken again could meet one (InUse).
/// Children run to exit under FORK, and such locks are taken under it.
static FORK: Mutex<()> = Mutex::new(());

fn unforked<T>(f: impl FnOnce() -> T) -> T {
    let _g = FORK.lock().unwrap_or_else(PoisonError::into_inner);
    f()
}

fn xengine(mode: &str, dir: &Path) -> (bool, String) {
    let bin = std::env::var("SNC_CXX_XENGINE").expect("set SNC_CXX_XENGINE to the built xengine");
    let out = unforked(|| Command::new(bin).arg(mode).arg(dir).output()).unwrap();
    let ok = out.status.success();
    (ok, if ok { String::from_utf8(out.stdout).unwrap() } else { String::from_utf8(out.stderr).unwrap() })
}

const LOST: &str = "acknowledged WAL records missing";

fn refused_by_both(dir: &Path) {
    let e = recover(dir).err().expect("Rust recovered a log with a lost middle flush");
    assert!(format!("{e:?}").contains(LOST), "{e:?}");
    let (ok, err) = xengine("read", dir);
    assert!(!ok && err.contains(LOST), "C++: {err}");
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// What Rust reads, in xengine's `read` format.
fn rust_view(dir: &Path) -> String {
    let (_, _, sb) = recover(dir).unwrap();
    let mut s = format!("sb {} {} {} {}\n", sb.generation, sb.next_lease, sb.active_ckpt, hex(&sb.uuid));
    if let Ok(h) = fs::read(dir.join("history")) {
        let forked = h[32..h.len() - 4].as_chunks().0.iter().map(|l| format!(" {}", u64::from_le_bytes(*l)));
        s += &format!("history {}{}\n", hex(&h[8..24]), forked.collect::<String>());
    }
    let end = wal::scan(dir, 0, &sb.uuid, wal::segments(dir, 0).unwrap()[0], |r| {
        let id = r.id.to_bytes();
        let (hi, lo) =
            (u64::from_le_bytes(id[..8].try_into().unwrap()), u64::from_le_bytes(id[8..].try_into().unwrap()));
        s += &format!(
            "rec {} {} {} {} {hi} {lo} {} {} {}\n",
            r.lsn,
            r.rec_type as u16,
            r.group_next as u16,
            r.type_id,
            r.version,
            r.schema_ver,
            hex(r.payload)
        );
    })
    .unwrap();
    s + &format!("end {} {} {}\n", end.next_lsn - 1, end.torn_tails, end.hole)
}

fn segment(dir: &Path) -> PathBuf {
    let segs = wal::segments(dir, 0).unwrap();
    assert_eq!(segs.len(), 1);
    wal::stream_dir(dir, 0).join(format!("{:016x}.wal", segs[0]))
}

/// Zeroes the first block of the flush holding `lsn`: a lost middle flush once later flushes follow.
fn lose_flush_at(dir: &Path, lsn: u64) {
    let path = segment(dir);
    let buf = fs::read(&path).unwrap();
    let at = (BLOCK..buf.len() - 56)
        .step_by(8)
        .find(|&at| wal::decode(&buf[at..]).is_some_and(|(r, _)| r.lsn == lsn))
        .unwrap();
    let block = at / BLOCK * BLOCK;
    OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0u8; BLOCK], block as u64).unwrap();
}

#[test]
#[ignore]
fn cxx_reads_a_rust_space_and_refuses_its_lost_middle_flush() {
    let d = TestDir::new("xe-rust");
    init(d.path(), &leases()).unwrap();
    let mut s = unforked(|| Shard::open(d.path(), &leases())).unwrap();
    let ids: Vec<_> = (0..20)
        .map(|i| {
            let p = s.create(TYPE_ID, &create_args(1000 + i, 1, b"a@b", b"n"));
            s.wait(p).id
        })
        .collect();
    for round in 0..10 {
        for &id in &ids {
            let p = s.execute(id, OP_DEPOSIT, &amount_args(1 + round, 2), ExecOptions::default());
            let _ = p;
        }
        s.commit();
    }
    drop(s);

    let (ok, cxx) = xengine("read", d.path());
    assert!(ok, "C++ refused a Rust-written space");
    let rust = rust_view(d.path());
    assert_eq!(rust.lines().count(), 2 + 20 + 200 + 1);
    assert_eq!(cxx, rust);

    lose_flush_at(d.path(), 100);
    refused_by_both(d.path());
}

#[test]
#[ignore]
fn cxx_reads_the_groups_rust_writes() {
    let d = TestDir::new("xe-groups");
    init(d.path(), &leases()).unwrap();
    drop(unforked(|| Shard::open(d.path(), &leases())).unwrap());
    let uuid = recover(d.path()).unwrap().2.uuid;
    let mut w = Writer::open(d.path(), 0, uuid, 1, 8 << 20, None).unwrap();
    let records = account_records(1..1001, false, |_| false);
    let payload = wal::decode(&records[0]).unwrap().0.payload;
    for i in 0..400 {
        for rest in (0..=i % 4).rev() {
            let rest = rest as usize * record_size(payload.len());
            w.append(RecType::Update, TYPE_ID, ObjectId::new(1, 1), i + 1, 1, payload, rest);
        }
    }
    w.flush();
    drop(w);
    let view = rust_view(d.path());
    assert!(view.ends_with("end 1000 0 0\n"));
    assert_eq!(xengine("read", d.path()), (true, view));
}

/// Both drop a group cut off, leave its LSNs unused, or the other would find a gap, and answer for it once.
#[test]
#[ignore]
fn cxx_reads_what_rust_logs_after_a_group_cut_off() {
    let d = TestDir::new("xe-group");
    init(d.path(), &leases()).unwrap();
    drop(unforked(|| Shard::open(d.path(), &leases())).unwrap());
    let seg = segment(d.path());
    let head = fs::read(&seg).unwrap()[..BLOCK].to_vec();
    fs::write(&seg, log(&head, &[&account_records(1..6, false, |lsn| lsn > 2)])).unwrap();
    let first = fs::read(d.path().join("history")).unwrap();

    for lsn in [6, 7, 8] {
        let mut s = unforked(|| Shard::open(d.path(), &leases())).unwrap();
        let p = s.create(TYPE_ID, &create_args(1, 1, b"a@b", b"n"));
        s.wait(p);
        drop(s);
        assert_eq!(recover(d.path()).unwrap().1[0].next_lsn, lsn + 1);
        let view = rust_view(d.path());
        assert_eq!(xengine("read", d.path()), (true, view.clone()));
        let history = view.lines().nth(1).unwrap();
        assert!(history.ends_with(" 5") && !history.contains(&hex(&first[8..24])), "{history}");
    }
}

/// Every torn image of rust/tests/end_of_log.rs that Rust reads, C++ reads the same, torn tails counted alike, and
/// what one refuses the other does.
#[test]
#[ignore]
fn torn_logs_are_read_alike() {
    let d = TestDir::new("xe-torn");
    init(d.path(), &leases()).unwrap();
    drop(unforked(|| Shard::open(d.path(), &leases())).unwrap());
    let seg = segment(d.path());
    let head = fs::read(&seg).unwrap()[..BLOCK].to_vec();
    let (mut read, mut refused) = (0, 0);
    for (name, image, _) in images(&head, &mut Rng(common::seed())) {
        fs::write(&seg, image).unwrap();
        let (ok, cxx) = xengine("read", d.path());
        match recover(d.path()) {
            Ok(_) => {
                assert!(ok, "{name}: {cxx}");
                assert_eq!(cxx, rust_view(d.path()), "{name}");
                read += 1;
            }
            Err(e) => {
                assert!(!ok && cxx.contains(LOST), "{name}: {e:?}, C++: {cxx}");
                refused += 1;
            }
        }
    }
    assert!(read > 100 && refused > 20, "{read} {refused}");
}

#[test]
#[ignore]
fn rust_recovers_a_cxx_space_and_refuses_its_lost_middle_flush() {
    let d = TestDir::new("xe-cxx");
    let (ok, cxx) = xengine("write", d.path());
    assert!(ok, "xengine write failed");
    assert_eq!(cxx.lines().count(), 1 + 12 * 20 + 1);

    let rust = rust_view(d.path());
    let (first, rest) = rust.split_once('\n').unwrap();
    let (cfirst, crest) = cxx.split_once('\n').unwrap();
    assert_eq!(rest, crest);
    assert_eq!(first, cfirst);

    let (objects, end, _) = recover(d.path()).unwrap();
    assert_eq!(end[0].next_lsn, 241);
    assert_eq!(objects.len(), 20);
    assert!(objects.values().all(|o| o.version == 12 && balance(&o.payload).0 >= 1110));

    lose_flush_at(d.path(), 101);
    refused_by_both(d.path());
}

const SB_BAD: &str = "is missing or has the wrong size";

/// Each engine's space with one superblock file cut short (its first slot still valid), then
/// missing, for each file in turn: both engines refuse, neither reinitializes.
fn superblock_damage_refused_by_both(dir: &Path) {
    for name in ["superblock.a", "superblock.b"] {
        let p = dir.join(name);
        let before = fs::read(&p).unwrap();
        OpenOptions::new().write(true).open(&p).unwrap().set_len(8192).unwrap();
        let refused = || {
            let e = recover(dir).err().expect("Rust recovered a space with a damaged superblock file");
            assert!(format!("{e:?}").contains(&format!("{name} {SB_BAD}")), "{e:?}");
            let (ok, err) = xengine("read", dir);
            assert!(!ok && err.contains(&format!("{name} {SB_BAD}")), "C++: {err}");
        };
        refused();
        assert_eq!(fs::read(&p).unwrap(), before[..8192]);
        fs::remove_file(&p).unwrap();
        refused();
        assert!(!p.exists());
        fs::write(&p, &before).unwrap();
    }
}

#[test]
#[ignore]
fn both_refuse_a_rust_space_with_a_damaged_superblock_file() {
    let d = TestDir::new("xe-sb-rust");
    init(d.path(), &leases()).unwrap();
    drop(unforked(|| Shard::open(d.path(), &leases())).unwrap());
    superblock_damage_refused_by_both(d.path());
}

#[test]
#[ignore]
fn both_refuse_a_cxx_space_with_a_damaged_superblock_file() {
    let d = TestDir::new("xe-sb-cxx");
    assert!(xengine("write", d.path()).0);
    superblock_damage_refused_by_both(d.path());
}

const SB_FILE: u64 = 2 * (8192 + (4 << 20));

fn rust_verdict(dir: &Path) -> String {
    match snc_core::check_placement(dir).unwrap() {
        snc_core::Placement::Pass(at) => format!("PASS {} {} {} {}\n", at[0][0], at[1][0], at[0][1], at[1][1]),
        snc_core::Placement::NoDevice => "NO_DEVICE\n".into(),
        snc_core::Placement::Unchecked(why) => format!("UNCHECKED: {why}\n"),
        snc_core::Placement::Fail(why) => format!("FAIL: {why}\n"),
    }
}

fn judged_alike(dir: &Path) -> String {
    let (ok, cxx) = xengine("placement", dir);
    assert!(ok, "{cxx}");
    assert_eq!(rust_verdict(dir), cxx);
    cxx
}

/// Both engines judge the same files the same way: spaces each engine made, sparse files, a slot
/// with no blocks, and (where cp can reflink, as on XFS) shared extents.
#[test]
#[ignore]
fn placement_judged_alike() {
    let d = TestDir::new("xe-place-rs");
    init_with(d.path(), &leases(), true).unwrap();
    let v = judged_alike(d.path());
    // SNC_PLACEMENT_EXPECT says what this file system must give: pass (ext4, XFS) or unchecked (any other,
    // even one with an extent map such as btrfs).
    match std::env::var("SNC_PLACEMENT_EXPECT").as_deref() {
        Ok("pass") => assert!(v.starts_with("PASS"), "{v}"),
        Ok("unchecked") => assert!(v.starts_with("UNCHECKED: file system type"), "{v}"),
        _ => {}
    }
    let c = TestDir::new("xe-place-cxx");
    let (ok, err) = xengine("write", c.path());
    assert!(ok, "{err}");
    judged_alike(c.path());

    let s = TestDir::new("xe-place-sparse");
    fs::create_dir_all(s.path()).unwrap();
    for n in ["superblock.a", "superblock.b"] {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(s.path().join(n))
            .unwrap()
            .set_len(SB_FILE)
            .unwrap();
    }
    let sparse = judged_alike(s.path());
    let b = OpenOptions::new().write(true).open(s.path().join("superblock.b")).unwrap();
    let a = OpenOptions::new().write(true).open(s.path().join("superblock.a")).unwrap();
    a.write_all_at(&vec![1u8; SB_FILE as usize], 0).unwrap();
    b.write_all_at(&[1u8; 8192], 0).unwrap();
    a.sync_all().unwrap();
    b.sync_all().unwrap();
    let one_slot = judged_alike(s.path());
    if v.starts_with("PASS") {
        assert!(sparse.starts_with("FAIL: superblock.a slot 0 has no device blocks"), "{sparse}");
        assert!(one_slot.starts_with("FAIL: superblock.b slot 1 has no device blocks"), "{one_slot}");
    }

    let copy = d.path().join("copy.a");
    let cp =
        unforked(|| Command::new("cp").arg("--reflink=always").arg(d.path().join("superblock.a")).arg(&copy).status());
    if v.starts_with("PASS") && cp.is_ok_and(|s| s.success()) {
        let shared = judged_alike(d.path());
        assert!(shared.starts_with("FAIL: superblock.a slot 0 shares its blocks"), "{shared}");
    }
}

/// How Rust reads one line, as `xengine maps` prints it.
fn read_map(line: &str) -> String {
    let sums = |m: Map| format!(" {:08x} {:08x}\n", m.crc(), m.shape_crc());
    let text = &line[2..];
    if line.starts_with('P') {
        return Placement::decode(text).map_or("malformed\n".into(), |p| format!("{p}{}", sums(p.map())));
    }
    let map = cluster::parse(text).and_then(Map::new);
    map.map_or_else(
        |why| why + "\n",
        |m| {
            let group = |g: &cluster::Group| {
                let one = |m: &cluster::Member| {
                    format!("[{}@{}:{}:{}:{}]", m.name, m.host, m.link_port, g.shards, m.client_port)
                };
                g.members.iter().map(one).collect::<String>() + ","
            };
            m.groups.iter().map(group).collect::<String>() + &sums(m)
        },
    )
}

fn random_map(rng: &mut Rng) -> String {
    let (v2, groups, epoch) = (rng.below(2) == 1, 1 + rng.below(9), 1 + rng.below(1 << 40));
    let mut nodes = Vec::new();
    let mut all = Vec::new();
    for g in 0..groups {
        let mut seats = Vec::new();
        for _ in 0..1 + rng.below(3) {
            nodes.push(format!("{}@h{}.lab:{}", nodes.len() * 7, rng.below(99), rng.below(65536)));
            seats.push(format!("{}:{}:{}", (nodes.len() - 1) * 7, 1 + rng.below(65535), rng.below(65536)));
        }
        all.push(format!(
            "{}/{:032x}/{}",
            1 + rng.below(256),
            u128::from(rng.next()) << 50 | u128::from(g),
            seats.join("+")
        ));
    }
    let (mut slots, mut left) = (Vec::new(), 4096);
    while left > 0 {
        let n = if slots.len() == 20 { left } else { 1 + rng.below(left) };
        slots.push(format!("{}*{n}", rng.below(groups)));
        left -= n;
    }
    let mut text = format!(
        "{} cluster={:032x} epoch={epoch} nodes={} groups={} slots={}",
        if v2 { "v2" } else { "v1" },
        u128::from(rng.next()),
        nodes.join(","),
        all.join(","),
        slots.join(",")
    );
    if groups > 1 && rng.below(2) == 1 {
        let (from, state) =
            (rng.below(groups - 1), ["prepared", "sealed", "staged", "committed"][rng.below(4) as usize]);
        text += &format!(
            " move={:016x}:{}:{from}:{}:{}:{state}",
            1 + rng.below(1 << 60),
            rng.below(4096),
            from + 1,
            epoch + 1
        );
    }
    if v2 && rng.below(2) == 1 {
        let (mut slot, mut came) = (0, Vec::new());
        while slot < 4096 && came.len() < 50 {
            came.push(format!("{slot}:{:x}:{}", 1 + rng.next() / 2, 1 + rng.below(epoch)));
            slot += 1 + rng.below(400);
        }
        text += &format!(" arrived={}", came.join(","));
    }
    text
}

/// Both engines read the same out of a placement map and a --cluster list, and write the map the same, whatever is
/// done to the text. C++ takes two kinds of text that nothing writes, and Rust refuses: a UUID or a move's ID that is not
/// all hex digits.
#[test]
#[ignore = "needs the C++ helper"]
fn both_read_every_map_the_same() {
    let mut rng = Rng(5);
    let mut lines = Vec::new();
    for _ in 0..400 {
        let good = random_map(&mut rng);
        lines.push(format!("P {good}"));
        let words: Vec<&str> = good.split(' ').collect();
        for _ in 0..12 {
            let mut b = good.clone().into_bytes();
            let at = rng.below(b.len() as u64) as usize;
            let other = rng.below(b.len() as u64) as usize;
            match rng.below(7) {
                0 => b[at] = b"0123456789,:*=@/+ avz"[rng.below(21) as usize],
                1 => drop(b.remove(at)),
                2 => b.insert(at, b"0123456789,:*=@/+ avz"[rng.below(21) as usize]),
                3 => b.truncate(at),
                4 => b.swap(at, other),
                // A part twice, or not at all.
                5 => b.extend(format!(" {}", words[rng.below(words.len() as u64) as usize]).into_bytes()),
                _ => {
                    let mut w = words.clone();
                    w.remove(rng.below(w.len() as u64) as usize);
                    b = w.join(" ").into_bytes();
                }
            }
            lines.push(format!("P {}", String::from_utf8(b).unwrap()));
        }
    }
    let good = ["a:1:1", "n1@a:1:2:3|n2@b:4:2:5", "h:7:256,h:8:1", "h: 7:+3x:0", "@h:1:1", "h:1:1:65535"];
    for list in good.into_iter().chain([
        "",
        ",",
        "h:1",
        "h:0:1",
        ":1:1",
        "h:1:0",
        "h:1:257",
        "h:1:1:65536",
        "h:x:1",
        "h:1:1:1:1",
    ]) {
        lines.push(format!("C {list}"));
        lines.push(format!("C {list},z:9:4"));
        lines.push(format!("C y:9:4|{list}"));
        for _ in 0..60 {
            let mut b = format!("{list},z:9:4").into_bytes();
            let at = rng.below(b.len() as u64) as usize;
            b[at] = b"0123456789,:|@- +xh"[rng.below(19) as usize];
            lines.push(format!("C {}", String::from_utf8(b).unwrap()));
        }
    }
    lines.push(format!("C {}", vec!["h:1:1"; 255].join(",")));
    lines.push(format!("C {}", vec!["h:1:1"; 256].join(",")));
    let dir = TestDir::new("maps");
    fs::create_dir(dir.path()).unwrap();
    let file = dir.path().join("maps");
    fs::write(&file, lines.join("\n") + "\n").unwrap();
    let (ok, theirs) = xengine("maps", &file);
    assert!(ok, "{theirs}");
    let theirs: Vec<&str> = theirs.lines().collect();
    assert_eq!(theirs.len(), lines.len());
    let (mut read, mut looser) = (0, 0);
    for (line, theirs) in lines.iter().zip(theirs) {
        let ours = read_map(line);
        if ours != format!("{theirs}\n") {
            let odd = |v: &str| !v.bytes().all(|c| c.is_ascii_hexdigit());
            let odd_id = line.split(' ').filter_map(|w| w.split_once('=')).any(|(k, v)| match k {
                "cluster" => odd(v),
                "groups" => v.split(',').any(|g| g.split('/').nth(1).is_some_and(odd)),
                "move" => v.split(':').next().is_some_and(odd),
                _ => false,
            });
            assert!(ours == "malformed\n" && odd_id, "{line}\n  C++: {theirs}\n  Rust: {ours}");
            looser += 1;
        }
        read += u32::from(line.starts_with('P') && ours != "malformed\n");
    }
    assert!(read > 600 && looser < 100, "{read} read, {looser} by C++ alone");
}
