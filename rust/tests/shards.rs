//! Several shards in one directory: who owns what, and what a start refuses.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use snc_core::account::{TYPE_ID, create_args};
use snc_core::lease::{Block, FIRST_BLOCK_LEASE, Leases};
use snc_core::testdir::{TestDir, leases};
use snc_core::{Config, ObjectId, OpenError, SLOTS, Shard, Status, owner, recover, wal};

fn start(dir: &Path, shards: u16) -> Result<Vec<Shard>, OpenError> {
    Shard::start(dir, &leases(), &Config::default(), shards, |_| {}, |_| Box::new(|| {}))
}

fn fill(all: &mut [Shard], n: usize) {
    for s in all {
        for _ in 0..n {
            create(s);
        }
    }
}

fn create(s: &mut Shard) -> ObjectId {
    let p = s.create(TYPE_ID, &create_args(1, 1, b"a@b", b"n"));
    let r = s.wait(p);
    assert_eq!(r.status, Status::Ok);
    r.id
}

fn refused(dir: &Path, shards: u16, why: &str) {
    match start(dir, shards).err() {
        Some(OpenError::Unsupported(m)) if m.contains(why) => {}
        e => panic!("{shards} shards: {e:?}"),
    }
}

#[test]
fn each_shard_keeps_its_own_objects() {
    let dir = TestDir::new("shards");
    let mut mine: HashMap<u16, HashSet<ObjectId>> = HashMap::new();
    let mut leases_used = HashSet::new();
    for _ in 0..2 {
        let entered = Mutex::new(Vec::new());
        let enter = |s| entered.lock().unwrap().push(s);
        let mut all = Shard::start(dir.path(), &leases(), &Config::default(), 3, enter, |_| Box::new(|| {})).unwrap();
        entered.lock().unwrap().sort_unstable();
        assert_eq!(*entered.lock().unwrap(), [0, 1, 2]);
        for (s, shard) in (0..).zip(&mut all) {
            let had: HashSet<ObjectId> = shard.objects().map(|(id, _)| *id).collect();
            assert_eq!(had, mine.get(&s).cloned().unwrap_or_default());
            for _ in 0..20 {
                let id = create(shard);
                assert!(shard.owns(id) && owner(id, 3) == s && usize::from(id.slot()) < SLOTS);
                assert!(mine.entry(s).or_default().insert(id));
                leases_used.insert((s, id.lease()));
            }
        }
    }
    assert_eq!(leases_used.iter().map(|l| l.1).collect::<HashSet<_>>().len(), 6, "two shards or starts share a lease");
    assert_eq!(recover(dir.path()).unwrap().0.len(), 120);
}

#[test]
fn the_directory_is_locked_until_the_last_shard_is_gone() {
    let dir = TestDir::new("shardlock");
    let mut all = start(dir.path(), 2).unwrap();
    all.pop();
    assert!(matches!(start(dir.path(), 2), Err(OpenError::InUse)));
    all.pop();
    start(dir.path(), 2).unwrap();
}

#[test]
fn another_number_of_shards_is_refused_once_there_are_records() {
    let dir = TestDir::new("shardcount");
    for shards in [4, 2, 3] {
        let lo = start(dir.path(), shards).unwrap()[0].lease_block().0; // no record yet
        assert_eq!(recover(dir.path()).unwrap().2.next_lease, lo + u64::from(shards)); // as C++ writes it
    }
    let mut all = start(dir.path(), 3).unwrap();
    fill(&mut all, 20);
    drop(all);
    let before = fs::read(dir.path().join("superblock.a")).unwrap();
    for shards in [1, 2, 4, 6] {
        refused(dir.path(), shards, "shards");
    }
    assert_eq!(fs::read(dir.path().join("superblock.a")).unwrap(), before);
    assert_eq!(start(dir.path(), 3).unwrap().iter().map(|s| s.objects().count()).sum::<usize>(), 60);
}

#[test]
fn records_of_a_shard_beyond_the_last_are_not_left_out() {
    let dir = TestDir::new("beyond");
    let mut all = start(dir.path(), 2).unwrap();
    create(&mut all[1]);
    drop(all);
    refused(dir.path(), 1, "s001");
    fs::create_dir(wal::stream_dir(dir.path(), 256)).unwrap(); // C++ has no such shard
    assert!(format!("{:?}", start(dir.path(), 2).err()).contains("unknown entry"));
}

#[test]
fn a_lost_or_swapped_stream_is_refused() {
    let dir = TestDir::new("loststream");
    let mut all = start(dir.path(), 2).unwrap();
    fill(&mut all, 1);
    drop(all);
    let (s0, s1, away) = (wal::stream_dir(dir.path(), 0), wal::stream_dir(dir.path(), 1), dir.path().join("wal/s002"));
    fs::rename(&s1, dir.path().with_extension("lost")).unwrap();
    refused(dir.path(), 2, "s001 is missing");
    fs::rename(dir.path().with_extension("lost"), &s1).unwrap();
    // Each file says which stream it belongs to.
    fs::rename(&s0, &away).unwrap();
    fs::rename(&s1, &s0).unwrap();
    fs::rename(&away, &s1).unwrap();
    assert!(matches!(start(dir.path(), 2), Err(OpenError::Corrupt(_))));
}

/// As `a_block_holding_an_id_already_in_the_log_is_refused`, with that ID in the last shard's log.
#[test]
fn a_block_any_shard_minted_from_is_refused() {
    let dir = TestDir::new("anylease");
    let at = |lo| Leases::new(7, move |want| Some(Block { lo, hi: lo + want, authority: 7 }));
    let start = |lo| Shard::start(dir.path(), &at(lo), &Config::default(), 2, |_| {}, |_| Box::new(|| {}));
    drop(start(FIRST_BLOCK_LEASE).unwrap());
    let names = ["superblock.a", "superblock.b"].map(|n| dir.path().join(n));
    let old = names.clone().map(|p| fs::read(p).unwrap());
    create(&mut start(FIRST_BLOCK_LEASE + 5).unwrap()[1]); // lease + 6
    names.iter().zip(&old).for_each(|(p, b)| fs::write(p, b).unwrap());
    match start(FIRST_BLOCK_LEASE + 6).err() {
        Some(OpenError::Corrupt(m) | OpenError::Lease(m)) if m.contains("in the fresh lease block") => {}
        e => panic!("{e:?}"),
    }
    assert!(start(FIRST_BLOCK_LEASE + 7).is_ok());
}

#[test]
fn a_first_start_cut_short_starts_again() {
    let dir = TestDir::new("cutshort");
    drop(start(dir.path(), 1).unwrap());
    fs::create_dir(wal::stream_dir(dir.path(), 1)).unwrap();
    let mut all = start(dir.path(), 4).unwrap();
    fill(&mut all, 1);
    drop(all);
    assert_eq!(start(dir.path(), 4).unwrap().len(), 4);
}
