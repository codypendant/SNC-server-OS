mod common;

use std::fs;

use common::{Rng, seed, state};
use snc_core::account::*;
use snc_core::testdir::{TestDir, lease_flags, leases, seg, snapshot};
use snc_core::{Durability, ExecOptions, ObjectId, OpenError, Shard, Status, init, recover};

const SEG: u64 = 4 << 20;

fn open(dir: &TestDir) -> Shard {
    Shard::open_with(dir.path(), &leases(), &seg(SEG)).unwrap()
}

fn fresh(tag: &str) -> (TestDir, Shard) {
    let d = TestDir::new(tag);
    init(d.path(), &leases()).unwrap();
    let s = open(&d);
    (d, s)
}

fn new_account(s: &mut Shard, balance: i64) -> ObjectId {
    let p = s.create(TYPE_ID, &create_args(balance, 1, b"a@b.c", b"name"));
    let r = s.wait(p);
    assert_eq!(r.status, Status::Ok);
    r.id
}

fn deposit(s: &mut Shard, id: ObjectId, amount: i64, opts: ExecOptions) -> snc_core::Pending {
    s.execute(id, OP_DEPOSIT, &amount_args(amount, 9), opts)
}

#[test]
fn a_durable_reply_is_released_only_after_commit() {
    let (_d, mut s) = fresh("ack");
    let id = new_account(&mut s, 10);
    let p = deposit(&mut s, id, 5, ExecOptions::default());
    let p = s.ready(p).expect_err("not durable before commit");
    let read = s.execute(id, OP_GET_BALANCE, &[], ExecOptions::default());
    let read = s.ready(read).expect_err("a default read waits for the object's last write");
    let peek = s.execute(id, OP_GET_BALANCE, &[], ExecOptions { allow_undurable: true, ..Default::default() });
    let peek = s.ready(peek).unwrap();
    assert!(!peek.durable);
    assert_eq!(balance(&peek.result), (15, 1));
    s.commit();
    let r = s.ready(p).unwrap();
    assert!(r.durable);
    assert_eq!((r.status, r.version, balance(&r.result)), (Status::Ok, 2, (15, 1)));
    assert!(s.ready(read).unwrap().durable);
}

#[test]
fn applied_mutations_answer_at_once() {
    let (_d, mut s) = fresh("applied");
    let id = new_account(&mut s, 0);
    let p = deposit(&mut s, id, 5, ExecOptions { durability: Durability::Applied, ..Default::default() });
    let r = s.ready(p).unwrap();
    assert!(!r.durable);
    assert_eq!(r.version, 2);
}

#[test]
fn refusals_change_nothing_and_report_like_the_cxx_engine() {
    let (_d, mut s) = fresh("refuse");
    let id = new_account(&mut s, 10);
    let missing = ObjectId::new(999, 1);
    let opt = ExecOptions::default();
    let cases: Vec<(snc_core::Pending, Status, u16, u64)> = vec![
        (s.execute(missing, OP_GET, &[], opt), Status::NotFound, 0, 0),
        (s.execute(id, 4242, &[], opt), Status::UnknownOp, 0, 0),
        (s.execute(id, OP_CREATE, &[], opt), Status::UnknownOp, 0, 0),
        (s.execute(id, OP_GET, &[1], opt), Status::BadArgs, 0, 0),
        (s.execute(id, OP_DEPOSIT, &[0; 8], opt), Status::BadArgs, 0, 1),
        (deposit(&mut s, id, 0, opt), Status::BadArgs, 0, 1),
        (deposit(&mut s, id, i64::MAX, opt), Status::App, APP_OVERFLOW, 1),
        (s.execute(id, OP_WITHDRAW, &amount_args(11, 1), opt), Status::App, APP_INSUFFICIENT_FUNDS, 1),
        (s.execute(id, OP_SET_EMAIL, &set_email_args(1, &[b'x'; 65]), opt), Status::BadArgs, 0, 1),
        (deposit(&mut s, id, 1, ExecOptions { expected_version: 7, ..opt }), Status::VersionConflict, 0, 1),
        (s.delete(id, opt), Status::App, APP_NOT_EMPTY, 1),
        (s.create(77, &[]), Status::TypeMismatch, 0, 0),
        (s.create(TYPE_ID, &[0; 185]), Status::BadArgs, 0, 0),
        (s.create(TYPE_ID, &create_args(-1, 1, b"", b"")), Status::App, APP_OVERFLOW, 0),
    ];
    for (i, (p, status, app, version)) in cases.into_iter().enumerate() {
        let r = s.ready(p).unwrap();
        assert_eq!((r.status, r.app_code, r.version), (status, app, version), "case {i}");
    }
    assert_eq!(s.durable_lsn(), 1, "no refusal logged anything");
    let r = {
        let p = s.execute(id, OP_GET_BALANCE, &[], opt);
        s.wait(p)
    };
    assert_eq!((r.version, balance(&r.result)), (1, (10, 0)));
}

#[test]
fn delete_hides_the_object_only_once_durable_and_ids_are_never_reused() {
    let (d, mut s) = fresh("delete");
    let id = new_account(&mut s, 0);
    let p = s.delete(id, ExecOptions::default());
    let gone = s.execute(id, OP_GET, &[], ExecOptions::default());
    let gone = s.ready(gone).expect_err("E_NOT_FOUND waits for the delete record");
    assert_eq!(s.wait(p).version, 2);
    assert_eq!(s.ready(gone).unwrap().status, Status::NotFound);
    assert_eq!(
        {
            let p = s.delete(id, ExecOptions::default());
            s.wait(p)
        }
        .status,
        Status::NotFound
    );
    let other = new_account(&mut s, 0);
    drop(s);
    let mut s = open(&d);
    assert!(state(&s).keys().eq([&other]));
    let next = new_account(&mut s, 0);
    assert!(next != id && next != other);
}

#[test]
fn reopen_recovers_exactly_the_acknowledged_state() {
    let (d, mut s) = fresh("reopen");
    let mut rng = Rng(seed());
    let mut ids = Vec::new();
    for i in 0..300 {
        match rng.below(4) {
            0 => ids.push(new_account(&mut s, rng.below(100) as i64)),
            _ if !ids.is_empty() => {
                let id = ids[rng.below(ids.len() as u64) as usize];
                let p = deposit(&mut s, id, 1 + rng.below(50) as i64, ExecOptions::default());
                s.wait(p);
            }
            _ => {}
        }
        if i % 50 == 0 && !ids.is_empty() {
            let id = ids.swap_remove(0);
            let r = {
                let p = s.execute(id, OP_GET_BALANCE, &[], ExecOptions::default());
                s.wait(p)
            };
            let (bal, _) = balance(&r.result);
            if bal > 0 {
                {
                    let p = s.execute(id, OP_WITHDRAW, &amount_args(bal, 3), ExecOptions::default());
                    s.wait(p)
                };
            }
            assert_eq!(
                {
                    let p = s.delete(id, ExecOptions::default());
                    s.wait(p)
                }
                .status,
                Status::Ok
            );
        }
    }
    let before = state(&s);
    drop(s);
    let s = open(&d);
    assert_eq!(state(&s), before);
    drop(s);
    assert_eq!(state(&open(&d)), before, "a second recovery from the same log agrees");
}

#[test]
fn unacknowledged_tail_is_lost_and_acknowledged_state_is_kept() {
    let (d, mut s) = fresh("tail");
    let id = new_account(&mut s, 0);
    let p = deposit(&mut s, id, 5, ExecOptions::default());
    s.wait(p);
    let _never_committed = deposit(&mut s, id, 7, ExecOptions::default());
    drop(s);
    let s = open(&d);
    let o = &state(&s)[&id];
    assert_eq!((o.0, balance(&o.1)), (2, (5, 1)));
}

#[test]
fn init_refuses_an_existing_directory_and_open_refuses_an_empty_one() {
    let (d, s) = fresh("init");
    drop(s);
    assert!(matches!(init(d.path(), &leases()), Err(OpenError::AlreadyInitialized)));
    let e = TestDir::new("empty");
    fs::create_dir_all(e.path()).unwrap();
    assert!(matches!(Shard::open(e.path(), &leases()), Err(OpenError::NotInitialized)));
}

#[test]
fn every_open_reserves_a_new_lease() {
    let (d, mut s) = fresh("lease");
    let a = new_account(&mut s, 0);
    drop(s);
    let mut s = open(&d);
    let b = new_account(&mut s, 0);
    assert_eq!(a.lo, b.lo);
    assert_ne!(a.hi, b.hi);
}

#[test]
fn segments_roll_over_and_recover_across_them() {
    let (d, mut s) = fresh("roll");
    let id = new_account(&mut s, 0);
    // Each commit writes at least one block, so 3,000 commits span several 4 MiB segments.
    for i in 1..=6000 {
        let p = deposit(&mut s, id, 1, ExecOptions::default());
        if i % 2 == 0 {
            s.wait(p);
        } else {
            let _ = s.ready(p).expect_err("committed with the next one");
        }
    }
    s.commit();
    drop(s);
    let n = fs::read_dir(snc_core::wal::stream_dir(d.path(), 0)).unwrap().count();
    assert!(n >= 3, "{n} segments");
    let s = open(&d);
    let o = &state(&s)[&id];
    assert_eq!((o.0, balance(&o.1)), (6001, (6000, 6000)));
}

#[test]
fn reports_whether_the_wal_uses_direct_io() {
    let (_d, s) = fresh("direct");
    eprintln!("O_DIRECT in {}: {}", std::env::temp_dir().display(), s.direct_io());
    if std::env::var_os("SNC_REQUIRE_DIRECT").is_some() {
        assert!(s.direct_io(), "the WAL fell back to buffered writes");
    }
}

#[test]
fn a_directory_has_one_owner_at_a_time() {
    let (d, s) = fresh("lock");
    assert!(matches!(Shard::open_with(d.path(), &leases(), &seg(SEG)), Err(OpenError::InUse)));
    drop(s);
    assert!(Shard::open_with(d.path(), &leases(), &seg(SEG)).is_ok());
}

#[test]
fn a_space_with_both_superblocks_damaged_is_corrupt_not_new() {
    let (d, s) = fresh("sbdamage");
    drop(s);
    for n in ["superblock.a", "superblock.b"] {
        fs::write(d.path().join(n), vec![0u8; 4096]).unwrap();
    }
    assert!(matches!(Shard::open_with(d.path(), &leases(), &seg(SEG)), Err(OpenError::Corrupt(_))));
}

/// Opening restores a newest generation that one file lost (design rule 4) before its own write,
/// so that generation keeps two copies.
#[test]
fn open_restores_the_lost_copy_of_the_newest_superblock() {
    let (d, mut s) = fresh("sbrestore");
    let a = new_account(&mut s, 0);
    drop(s);
    let spacing = 8192 + (4 << 20);
    let slot_gen = |b: &[u8], k: usize| u64::from_le_bytes(b[k * spacing + 16..k * spacing + 24].try_into().unwrap());
    let fa = fs::read(d.path().join("superblock.a")).unwrap();
    let k = if slot_gen(&fa, 0) > slot_gen(&fa, 1) { 0 } else { 1 };
    let slot = k * spacing..k * spacing + 8192;
    let mut fb = fs::read(d.path().join("superblock.b")).unwrap();
    fb[k * spacing + 41] ^= 1;
    fs::write(d.path().join("superblock.b"), &fb).unwrap();
    let s = open(&d);
    assert!(s.objects().any(|(id, _)| *id == a));
    drop(s);
    let fb = fs::read(d.path().join("superblock.b")).unwrap();
    assert_eq!(fb[slot.clone()], fa[slot], "the newest generation was not restored to superblock.b");
}

#[test]
fn a_damaged_newest_superblock_never_mints_a_used_lease_again() {
    let (d, mut s) = fresh("sbnewest");
    let a = new_account(&mut s, 0);
    drop(s);
    // Both copies of the newest generation: slot g mod 2 of each file, 4 MiB + 8 KiB apart.
    let spacing = 8192 + (4 << 20);
    let slot_gen = |b: &[u8], k: usize| u64::from_le_bytes(b[k * spacing + 16..k * spacing + 24].try_into().unwrap());
    let a0 = fs::read(d.path().join("superblock.a")).unwrap();
    let k = if slot_gen(&a0, 0) > slot_gen(&a0, 1) { 0 } else { 1 };
    for n in ["superblock.a", "superblock.b"] {
        let mut b = fs::read(d.path().join(n)).unwrap();
        b[k * spacing + 41] ^= 1;
        fs::write(d.path().join(n), b).unwrap();
    }
    let mut s = open(&d);
    let b = new_account(&mut s, 0);
    assert_ne!(a.hi, b.hi);
}

#[test]
fn state_this_engine_would_ignore_is_refused_and_left_alone() {
    let (d, s) = fresh("foreign");
    drop(s);
    for n in ["ckpt", "ha-hold", "history", "lease_authority", "links_generation", "node", "placement"] {
        let p = d.path().join(n);
        std::fs::write(&p, b"standby").unwrap();
        let before = snapshot(d.path());
        let opened = Shard::open_with(d.path(), &leases(), &seg(SEG));
        assert!(before == snapshot(d.path()), "{n}: the refusal changed the directory");
        match opened {
            Err(OpenError::Unsupported(m)) => assert!(m.starts_with(n), "{m}"),
            r => panic!("{n}: {:?}", r.map(|_| ())),
        }
        std::fs::remove_file(&p).unwrap();
    }
    assert!(Shard::open_with(d.path(), &leases(), &seg(SEG)).is_ok());
}

/// Fields a later build wrote, in every copy.
#[test]
fn superblock_fields_this_engine_would_ignore_are_refused_and_left_alone() {
    let (d, s) = fresh("fields");
    drop(s);
    let crc32c = |b: &[u8]| {
        !b.iter().fold(!0u32, |c, &x| {
            (0..8).fold(c ^ u32::from(x), |c, _| if c & 1 != 0 { (c >> 1) ^ 0x82f6_3b78 } else { c >> 1 })
        })
    };
    for n in ["superblock.a", "superblock.b"] {
        let mut b = fs::read(d.path().join(n)).unwrap();
        for slot in b.chunks_mut(8192 + (4 << 20)) {
            slot[100] = 1;
            slot[12..16].fill(0);
            let crc = crc32c(&slot[..8192]);
            slot[12..16].copy_from_slice(&crc.to_le_bytes());
        }
        fs::write(d.path().join(n), b).unwrap();
    }
    let before = snapshot(d.path());
    match Shard::open_with(d.path(), &leases(), &seg(SEG)) {
        Err(OpenError::Unsupported(m)) => assert!(m.starts_with("superblock fields"), "{m}"),
        r => panic!("{:?}", r.map(|_| ())),
    }
    assert!(before == snapshot(d.path()));
}

/// C++ locks the directory itself, so that is the lock to take.
#[test]
fn the_lock_is_on_the_directory_itself() {
    let (d, s) = fresh("dirlock");
    let dir = fs::File::open(d.path()).unwrap();
    assert!(dir.try_lock().is_err());
    drop(s);
    dir.try_lock().unwrap();
    assert!(matches!(Shard::open_with(d.path(), &leases(), &seg(SEG)), Err(OpenError::InUse)));
}

#[test]
fn a_relative_name_without_a_parent_is_a_directory_too() {
    let d = TestDir::new("relative");
    fs::create_dir(d.path()).unwrap();
    // The admin port is taken, so the server ends once it has opened the directory.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    server
        .current_dir(d.path())
        .args(["--shards", "1", "--port", "0", "--admin-port", &port, "--data-dir", "space"])
        .args(lease_flags());
    assert!(!server.status().unwrap().success());
    assert!(recover(&d.path().join("space")).is_ok());
}
