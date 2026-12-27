mod common;
use std::fs;
use snc_core::account::*;
use snc_core::testdir::TestDir;
use snc_core::wal;
use snc_core::{Shard, init};

#[test]
fn duet_renamed_segment() {
    let d = TestDir::new("duet_rename");
    init(d.path()).unwrap();
    let mut s = Shard::open(d.path()).unwrap();
    for i in 0..20 { let _ = s.create(TYPE_ID, &create_args(100, i, b"n", b"e")); }
    s.commit();
    let before = s.objects().count();
    drop(s);
    let first = *wal::segments(d.path()).unwrap().last().unwrap();
    let seg = wal::stream_dir(d.path()).join(format!("{first:016x}.wal"));
    fs::rename(&seg, wal::stream_dir(d.path()).join("junk.wal")).unwrap();
    match Shard::open(d.path()) {
        Ok(s2) => println!("DUET: before={before} reopened OK with {} objects", s2.objects().count()),
        Err(e) => println!("DUET: before={before} refused: {e:?}"),
    }
}
