//! Starts from a checkpoint: what it holds, and what a directory with parts of its log gone is taken for
//! (docs/RUST_STAGE2_DESIGN.md section 3, rules E and L).

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

use common::{Rng, account_records, copy, crc32c, leftover, log, seed, segment, state};
use snc_core::account::*;
use snc_core::testdir::{TestDir, leases, seg, snapshot};
use snc_core::wal::{self, BLOCK, RecType, Record, encode, record_size, segments, stream_dir};
use snc_core::{Checkpointer, ExecOptions, Manifest, ObjectId, OpenError, Shard, Status, owner, recover};

type State = HashMap<ObjectId, (u64, Vec<u8>)>;

fn start(dir: &Path, shards: u16) -> Result<(Checkpointer, Vec<Shard>), OpenError> {
    Shard::start(dir, &leases(), &seg(4 << 20), shards, |_| {}, |_| Box::new(|| {}))
}

fn all(shards: &[Shard]) -> State {
    shards.iter().flat_map(state).collect()
}

/// Creates, deposits and deletes, `n` on each shard, all acknowledged.
fn work(shards: &mut [Shard], n: usize, rng: &mut Rng) {
    for s in shards {
        let mut ids: Vec<ObjectId> = s.objects().map(|(id, _)| *id).collect();
        let mut waiting = Vec::new();
        for _ in 0..n {
            let at = rng.below(ids.len().max(1) as u64) as usize;
            let opts = ExecOptions::default();
            waiting.push(match rng.below(4) {
                _ if ids.is_empty() => s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n")),
                0 => s.delete(ids.swap_remove(at), opts), // refused if a balance is left
                1 => s.execute(ids[at], OP_DEPOSIT, &amount_args(1, 1), opts),
                _ => s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n")),
            });
        }
        s.commit();
        for p in waiting {
            assert!(matches!(s.wait(p).status, Status::Ok | Status::App));
        }
    }
}

/// One checkpoint, with work between the turns of its walks.
fn take(ckpt: &mut Checkpointer, shards: &mut [Shard], rng: &mut Rng) {
    ckpt.take(|at, done| {
        shards.iter_mut().for_each(|s| s.begin_checkpoint(at, done.clone()));
        drop(done);
        while shards.iter().any(Shard::checkpointing) {
            for s in 0..shards.len() {
                work(&mut shards[s..=s], 20, rng);
                shards[s].step_checkpoint();
            }
        }
    });
}

/// Two shards with four segments each: the checkpoint begins in the second, and records follow it in the second and the
/// third. The fourth is empty. The first is one that the checkpoint had no time to delete.
fn space(d: &Path) -> State {
    let mut rng = Rng(seed());
    let (_, mut shards) = start(d, 2).unwrap();
    work(&mut shards, 1500, &mut rng);
    drop(shards);
    let (mut ckpt, mut shards) = start(d, 2).unwrap();
    work(&mut shards, 100, &mut rng);
    let covered = [0, 1].map(|s| segment(d, s, 1)).map(|p| (fs::read(&p).unwrap(), p));
    take(&mut ckpt, &mut shards, &mut rng);
    work(&mut shards, 100, &mut rng);
    drop((ckpt, shards));
    for (b, p) in covered {
        assert!(!p.exists());
        fs::write(p, b).unwrap();
    }
    let (_, mut shards) = start(d, 2).unwrap();
    work(&mut shards, 100, &mut rng);
    drop(shards);
    let (_, shards) = start(d, 2).unwrap();
    all(&shards)
}

fn refused(dir: &Path, shards: u16, why: &str) {
    let before = snapshot(dir);
    let e = format!("{:?}", start(dir, shards).err().unwrap_or_else(|| panic!("started, expected {why}")));
    assert!(e.contains(why), "{e}, expected {why}");
    assert!(before == snapshot(dir), "{why}: something changed");
}

#[test]
fn images_and_the_log_behind_them_give_the_last_state() {
    let mut rng = Rng(seed());
    let d = TestDir::new("ckpt");
    let mut want = State::new();
    for round in 0..4 {
        let (mut ckpt, mut shards) = start(d.path(), 2).unwrap();
        assert!(all(&shards) == want, "round {round}");
        for _ in 0..2 {
            work(&mut shards, 1000, &mut rng);
            take(&mut ckpt, &mut shards, &mut rng);
        }
        work(&mut shards, 50, &mut rng);
        want = all(&shards);
        drop((ckpt, shards));
        // Nothing before the segment the checkpoint begins in is needed.
        let (_, _, sb) = recover(d.path()).unwrap();
        let m = Manifest::read(d.path(), sb.active_ckpt, &sb.uuid).unwrap();
        for (s, &from) in (0..).zip(&m.start_lsn) {
            let covered = |p: &&[u64]| p[1] <= from;
            for p in segments(d.path(), s).unwrap().windows(2).filter(covered) {
                fs::remove_file(segment(d.path(), s, p[0])).unwrap();
            }
        }
    }
    assert!(all(&start(d.path(), 2).unwrap().1) == want);
}

#[test]
fn another_number_of_shards_moves_the_objects_to_their_owners() {
    let mut rng = Rng(seed());
    let d = TestDir::new("reshard");
    let (mut want, mut was, mut epoch) = (State::new(), 1, 1);
    for shards in [1, 2, 4, 4, 1, 3, 2, 1, 4] {
        let (mut ckpt, mut all_shards) = start(d.path(), shards).unwrap();
        epoch += u32::from(shards != was);
        assert!(all(&all_shards) == want, "{was} to {shards}");
        assert_eq!((ckpt.remapped, all_shards[0].map_epoch()), (shards != was, epoch));
        assert_eq!(wal::streams(d.path()).unwrap(), (0..shards).collect::<Vec<_>>());
        for (s, shard) in (0..).zip(&all_shards) {
            assert!(shard.objects().all(|(id, _)| owner(*id, shards) == s));
        }
        if was == 1 {
            take(&mut ckpt, &mut all_shards, &mut rng);
        }
        work(&mut all_shards, 500, &mut rng);
        (want, was) = (all(&all_shards), shards);
    }
    // The epoch ends before it wraps.
    let sb = recover(d.path()).unwrap().2;
    let manifest = d.path().join(format!("ckpt/{:016x}/manifest", sb.active_ckpt));
    let mut b = fs::read(&manifest).unwrap();
    b[36..40].fill(0xff);
    let end = b.len() - 4;
    let crc = crc32c(&b[..end]).to_le_bytes();
    b[end..].copy_from_slice(&crc);
    fs::write(&manifest, b).unwrap();
    refused(d.path(), 2, "changed too often");
    assert!(all(&start(d.path(), 4).unwrap().1) == want);
}

#[test]
fn a_stream_that_goes_leaves_its_torn_tail_counted_and_a_new_history() {
    let d = TestDir::new("reshard-end");
    let (_, mut shards) = start(d.path(), 2).unwrap();
    work(&mut shards, 5, &mut Rng(seed()));
    drop(shards);
    let first = *segments(d.path(), 1).unwrap().last().unwrap();
    let mut log = fs::read(segment(d.path(), 1, first)).unwrap();
    let end = log.iter().rposition(|&b| b != 0).unwrap().next_multiple_of(BLOCK);
    log[end..end + 100].fill(7);
    fs::write(segment(d.path(), 1, first), log).unwrap();
    // Its LSN 1 was the last of a group that recovery dropped.
    let file = d.path().join("history");
    let mut b = fs::read(&file).unwrap();
    b.truncate(24);
    b.extend([2u64, 0, 1].iter().flat_map(|n| n.to_le_bytes()));
    let crc = crc32c(&b);
    b.extend(crc.to_le_bytes());
    fs::write(&file, &b).unwrap();

    let entered = Mutex::new(Vec::new());
    let enter = |s| entered.lock().unwrap().push(s);
    let (_, shards) = Shard::start(d.path(), &leases(), &seg(4 << 20), 1, enter, |_| Box::new(|| {})).unwrap();
    assert_eq!(*entered.lock().unwrap(), [0]);
    assert_eq!(shards[0].torn_tails(), 1);
    let now = fs::read(&file).unwrap();
    assert!(now[8..24] != b[8..24] && now[32..48] == [0; 16]);
}

#[test]
fn a_log_with_segments_gone_is_refused_unless_the_checkpoint_covers_them() {
    let (base, d) = (TestDir::new("gone-base"), TestDir::new("gone"));
    let want = space(base.path());
    let d = d.path();
    for s in 0..2 {
        let [covered, needed, _, newest] = segments(base.path(), s).unwrap()[..] else { panic!() };
        let gone = |which: &[u64]| {
            copy(base.path(), d);
            which.iter().for_each(|&f| fs::remove_file(segment(d, s, f)).unwrap());
        };
        gone(&[covered]);
        assert!(all(&start(d, 2).unwrap().1) == want);
        let no_segment = format!("WAL stream s{s:03} has no segment");
        let missing = |f| format!("WAL missing records before {}", segment(d, s, f).display());
        let all_of_it = segments(base.path(), s).unwrap();
        gone(&[covered, needed]);
        refused(d, 2, &missing(all_of_it[2]));
        gone(&all_of_it);
        refused(d, 2, &no_segment);
        gone(&all_of_it[..3]);
        refused(d, 2, &missing(newest));
        gone(&[needed]);
        refused(d, 2, &format!("s{s:03}"));
        copy(base.path(), d);
        fs::remove_dir_all(stream_dir(d, s)).unwrap();
        refused(d, 2, &no_segment);
        refused(d, 1, &no_segment); // no way round it
        refused(d, 4, &no_segment);
        // The oldest is there, but its records end before the checkpoint begins.
        gone(&all_of_it[1..]);
        refused(d, 2, "WAL records missing from LSN");
        // S2-5, a stated limit: one copy does not show that its newest segments are gone.
        gone(&[newest]);
        assert!(all(&start(d, 2).unwrap().1) == want);
        gone(&all_of_it[2..]);
        assert!(all(&start(d, 2).unwrap().1) != want);
    }
    copy(base.path(), d);
    fs::remove_dir_all(d.join("wal")).unwrap();
    refused(d, 2, "missing: ");
}

/// Every start begins a segment, so each round adds one.
#[test]
fn a_checkpoint_deletes_the_segments_before_a_real_one_it_covers() {
    let (d, mut rng) = (TestDir::new("reclaim"), Rng(seed()));
    for _ in 0..4 {
        work(&mut start(d.path(), 1).unwrap().1, 50, &mut rng);
    }
    let segs = || segments(d.path(), 0).unwrap();
    let old = segs();
    let (mut ckpt, mut shards) = start(d.path(), 1).unwrap();
    work(&mut shards, 50, &mut rng);
    let newest = *segs().last().unwrap();
    // A stray under a segment's name ends nothing (AFR-R-48).
    let stray = segment(d.path(), 0, old[1] + 1);
    fs::write(&stray, [0; BLOCK]).unwrap();
    assert_eq!(ckpt.take_from(&mut shards).1, 4);
    assert_eq!(segs(), [old[1], newest]);
    let want = all(&shards);
    drop((ckpt, shards));
    assert!(all(&start(d.path(), 1).unwrap().1) == want);
}

/// The log goes on in new segments while the checkpoint is written: the one it begins in stays.
#[test]
fn a_checkpoint_keeps_the_log_from_its_start_on() {
    let d = TestDir::new("rollover");
    let (mut ckpt, mut shards) = start(d.path(), 1).unwrap();
    let create = |s: &mut Shard, n| {
        let made: Vec<_> = (0..n).map(|_| s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"))).collect();
        made.into_iter().for_each(|p| assert_eq!(s.wait(p).status, Status::Ok));
    };
    let segs = || segments(d.path(), 0).unwrap();
    let s = &mut shards[0];
    while segs().len() < 2 {
        create(s, 1000);
    }
    let old = segs();
    create(s, 1000);
    let (_, deleted) = ckpt.take(|at, done| {
        s.begin_checkpoint(at, done);
        while segs().len() < 4 {
            create(s, 1000);
        }
        while s.checkpointing() {
            s.step_checkpoint();
        }
    });
    assert!(deleted == 1 && segs()[0] == old[1]);
    let want = all(&shards);
    drop((ckpt, shards));
    assert!(all(&start(d.path(), 1).unwrap().1) == want);
}

/// C++ names its spare in the header before it renames the file.
#[test]
fn a_spare_that_was_taken_gets_its_name_at_the_next_start() {
    let (base, d) = (TestDir::new("spare-base"), TestDir::new("spare"));
    let want = space(base.path());
    let d = d.path();
    let newest = *segments(base.path(), 1).unwrap().last().unwrap();
    let (named, spare) = (segment(d, 1, newest), stream_dir(d, 1).join("spare.tmp"));
    let with = |change: &dyn Fn(&mut Vec<u8>)| {
        copy(base.path(), d);
        let mut b = fs::read(&named).unwrap();
        change(&mut b);
        fs::write(&spare, b).unwrap();
    };
    with(&|_| {});
    refused(d, 2, "WAL spare names an existing segment");
    fs::remove_file(&named).unwrap();
    assert!(recover(d).is_err_and(|e| format!("{e:?}").contains("its name first")));
    assert!(all(&start(d, 2).unwrap().1) == want);

    with(&|_| {});
    fs::remove_file(&named).unwrap();
    fs::copy(&spare, stream_dir(d, 0).join("spare.tmp")).unwrap();
    refused(d, 2, "WAL spare has a header for another stream, space or format");
    // One that is right gets no name before all are looked at.
    let (named0, spare0) =
        (segment(d, 0, *segments(base.path(), 0).unwrap().last().unwrap()), stream_dir(d, 0).join("spare.tmp"));
    with(&|_| {});
    fs::rename(&named0, &spare0).unwrap();
    refused(d, 2, "WAL spare names an existing segment");
    assert!(spare0.exists() && !named0.exists());
    with(&|b| {
        b[12..16].fill(0);
        b[24..32].fill(0); // no segment begins at LSN 0
        let crc = crc32c(&b[..48]);
        b[12..16].copy_from_slice(&crc.to_le_bytes());
    });
    refused(d, 2, "WAL spare has a header for another");
    with(&|b| b[1] ^= 1);
    assert!(all(&start(d, 2).unwrap().1) == want, "only the header torn");
    with(&|b| (b[1], *b.last_mut().unwrap()) = (0, 1));
    refused(d, 2, "WAL spare holds data but no valid header");
}

#[test]
fn a_leftover_stream_is_removed_only_if_the_checkpoint_agrees_with_all_of_them() {
    let (base, d, later) = (TestDir::new("left-base"), TestDir::new("left"), TestDir::new("left-later"));
    let want = space(base.path());
    let d = d.path();
    let streams = || fs::read_dir(d.join("wal")).unwrap().count();
    let segs = segments(base.path(), 0).unwrap();

    // As it was written, and with its removal begun.
    for begun in 0..=segs.len() {
        copy(base.path(), d);
        leftover(base.path(), d, 2);
        leftover(base.path(), d, 3);
        segs[..begun].iter().for_each(|&f| fs::remove_file(segment(d, 2, f)).unwrap());
        assert!(all(&start(d, 2).unwrap().1) == want);
        assert_eq!(streams(), 2, "{begun}");
    }
    // One of them knows more than the checkpoint and its log.
    let opts = ExecOptions::default();
    let (create, deposit) = (create_args(0, 1, b"a@b", b"n"), amount_args(1, 1));
    for (newer, what) in [2, 3].into_iter().flat_map(|n| ["create", "update", "delete"].map(|w| (n, w))) {
        copy(base.path(), later.path());
        let (_, mut shards) = start(later.path(), 2).unwrap();
        let s = &mut shards[0];
        let empty = s.objects().find(|(_, o)| balance(&o.payload).0 == 0).map(|(id, _)| *id).unwrap();
        let p = match what {
            "create" => s.create(TYPE_ID, &create),
            "update" => s.execute(empty, OP_DEPOSIT, &deposit, opts),
            _ => s.delete(empty, opts),
        };
        assert_eq!(s.wait(p).status, Status::Ok);
        drop(shards);
        copy(base.path(), d);
        leftover(base.path(), d, 5 - newer);
        leftover(later.path(), d, newer);
        refused(d, 2, &format!("WAL stream s{newer:03} is not one of the checkpoint's"));
    }
    // The same version of an object, also with other contents (AFR-R-65: a transfer that C++ forgot), agrees; a delete of
    // one that is there does not.
    let id = ObjectId::new(1, 1);
    let delete = |lsn| {
        let (rec_type, type_id, payload) = (RecType::Delete, TYPE_ID, &[][..]);
        let r = Record { lsn, rec_type, type_id, id, version: lsn, schema_ver: 1, group_next: false, payload };
        let mut b = vec![0; record_size(0)];
        encode(&r, &mut b);
        b
    };
    for what in ["same", "other", "delete"] {
        let _ = fs::remove_dir_all(d);
        drop(start(d, 2).unwrap());
        let mut records = account_records(1..4, false, |_| false);
        let write = |stream, records: &[Vec<u8>]| {
            let seg = segment(d, stream, 1);
            let head = fs::read(&seg).unwrap()[..BLOCK].to_vec();
            fs::write(seg, log(&head, &[records])).unwrap();
        };
        write(owner(id, 2), &records);
        if what == "other" {
            let last = &mut records[2];
            last[56] ^= 8; // the balance
            let crc = crc32c(&last[4..]);
            last[..4].copy_from_slice(&crc.to_le_bytes());
        } else if what == "delete" {
            records[1] = delete(2);
            records.truncate(2);
        }
        leftover(d, d, 2);
        write(2, &records);
        if what != "delete" {
            drop(start(d, 2).unwrap());
            assert_eq!(streams(), 2);
        } else {
            refused(d, 2, "WAL stream s002 is not one of the checkpoint's");
        }
    }
    // A gap no removal leaves.
    copy(base.path(), d);
    leftover(base.path(), d, 2);
    fs::remove_file(segment(d, 2, segs[1])).unwrap();
    refused(d, 2, "s002");
}

#[test]
fn a_part_ends_only_once_everything_it_may_hold_is_in_the_log() {
    let d = TestDir::new("part-wait");
    let (mut ckpt, mut shards) = start(d.path(), 1).unwrap();
    let s = &mut shards[0];
    let p = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
    let gone = s.wait(p).id;
    let mut waiting = vec![s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"))];
    let objects = ckpt.take(|at, done| {
        s.begin_checkpoint(at, done);
        waiting.push(s.delete(gone, ExecOptions::default()));
        waiting.push(s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n")));
        for _ in 0..100 {
            s.step_checkpoint();
            assert!(s.checkpointing());
            sleep(Duration::from_millis(1));
        }
        s.commit();
        while s.checkpointing() {
            s.step_checkpoint();
        }
    });
    assert_eq!(objects, (1, 0));
    waiting.into_iter().for_each(|p| assert_eq!(s.ready(p).unwrap().status, Status::Ok));
    drop((ckpt, shards));
    let after = all(&start(d.path(), 1).unwrap().1);
    assert!(after.len() == 2 && !after.contains_key(&gone));
}

/// Each file by itself is sound.
#[test]
fn a_part_that_is_not_the_one_the_manifest_names_is_refused() {
    let d = TestDir::new("part-other");
    let (mut ckpt, mut shards) = start(d.path(), 1).unwrap();
    for _ in 0..2 {
        let p = shards[0].create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
        shards[0].wait(p);
    }
    ckpt.take_from(&mut shards);
    let dir = |seq| d.path().join(format!("ckpt/{seq:016x}"));
    let older = fs::read(dir(2).join("part-000.ckpt")).unwrap();
    ckpt.take_from(&mut shards);
    drop((ckpt, shards));
    let (part, manifest) = (dir(3).join("part-000.ckpt"), dir(3).join("manifest"));
    let whole = fs::read(&part).unwrap();
    assert!(whole[BLOCK..] == older[BLOCK..]);
    fs::write(&part, &older).unwrap();
    refused(d.path(), 1, "bad checkpoint part header");

    let mut twice = whole.clone();
    let one = (whole.len() - BLOCK) / 2;
    twice.copy_within(BLOCK..BLOCK + one, BLOCK + one);
    fs::write(&part, twice).unwrap();
    refused(d.path(), 1, "checkpoint part differs from its manifest");

    fs::write(&part, whole).unwrap();
    let sb = recover(d.path()).unwrap().2;
    let mut m = Manifest::read(d.path(), 3, &sb.uuid).unwrap();
    m.parts[0].objects += 1;
    fs::write(manifest, m.encode(&sb.uuid)).unwrap();
    refused(d.path(), 1, "checkpoint part differs from its manifest");
}

#[test]
fn a_type_this_build_does_not_know_and_an_object_of_another_shard_are_refused() {
    let d = TestDir::new("foreign");
    drop(start(d.path(), 2).unwrap());
    let sb = recover(d.path()).unwrap().2;
    let path = d.path().join("ckpt/0000000000000001/manifest");
    let whole = fs::read(&path).unwrap();
    let mut other = whole[..whole.len() - 4].to_vec();
    let at = other.windows(7).position(|w| w == b"Account").unwrap();
    other[at] = b'a';
    other.extend(crc32c(&other).to_le_bytes());
    assert!(Manifest::read(d.path(), 1, &sb.uuid).is_ok());
    fs::write(&path, other).unwrap();
    refused(d.path(), 2, "type catalog mismatch for type 256 (account): refusing to start");
    fs::write(&path, whole).unwrap();

    let stream = 1 - owner(ObjectId::new(1, 1), 2);
    let seg = segment(d.path(), stream, 1);
    let head = fs::read(&seg).unwrap()[..BLOCK].to_vec();
    fs::write(seg, log(&head, &[&account_records(1..2, false, |_| false)])).unwrap();
    refused(d.path(), 2, "record in the wrong shard's stream");
}

/// A checkpoint that begins at LSN 51 and holds a change of LSN 60, which its walk came to after that. And one that begins
/// at 52 behind a delete, so nothing in it is as new. The log was on disk up to there both times: what is left of a flush
/// before that is no torn tail.
#[test]
fn a_log_that_ends_before_what_the_checkpoint_holds_is_refused() {
    let during = (true, 60, &[(20, false), (50, false), (51, false), (60, false), (61, true), (80, true)][..]);
    for (during, reaches, cuts) in [during, (false, 51, &[(20, false), (51, false), (52, true)])] {
        let d = TestDir::new("before-start");
        let (mut ckpt, mut shards) = start(d.path(), 1).unwrap();
        let s = &mut shards[0];
        let (create, opts) = (create_args(0, 1, b"a@b", b"n"), ExecOptions::default());
        let first = s.create(TYPE_ID, &create);
        let id = s.wait(first).id;
        let mut waiting: Vec<_> = (0..49).map(|_| s.create(TYPE_ID, &create)).collect();
        if !during {
            waiting.push(s.delete(id, opts));
        }
        ckpt.take(|at, done| {
            s.begin_checkpoint(at, done);
            if during {
                waiting.extend((0..10).map(|_| s.execute(id, OP_DEPOSIT, &amount_args(1, 1), opts)));
            }
            waiting.extend((0..40).map(|_| s.create(TYPE_ID, &create)));
            s.commit();
            while s.checkpointing() {
                s.step_checkpoint();
            }
        });
        waiting.into_iter().for_each(|p| assert_eq!(s.wait(p).status, Status::Ok));
        drop((ckpt, shards));
        let seg = segment(d.path(), 0, 1);
        let whole = fs::read(&seg).unwrap();
        let record = |lsn: u64| {
            let is = |at: &usize| whole[at + 8..at + 16] == lsn.to_le_bytes() && matches!(whole[at + 16], 1..=3);
            (BLOCK..).step_by(8).find(is).unwrap()
        };
        for &(lsn, starts) in cuts {
            let mut b = whole.clone();
            b[record(lsn) + 24] ^= 1;
            fs::write(&seg, b).unwrap();
            if starts {
                let c = TestDir::new("before-start-ok");
                copy(d.path(), c.path());
                assert!(all(&start(c.path(), 1).unwrap().1).len() >= 49); // S2-5
            } else {
                let why = format!("missing from LSN {lsn}: the checkpoint was taken with the log up to LSN {reaches}");
                refused(d.path(), 1, &why);
            }
        }
    }
}
