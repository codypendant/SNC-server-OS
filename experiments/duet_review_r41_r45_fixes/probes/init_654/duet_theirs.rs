use std::fs;
use snc_core::testdir::TestDir;
use snc_core::{init, OpenError};
#[test]
fn lone_superblock_b_is_kept() {
    let d = TestDir::new("duet-theirs");
    fs::create_dir_all(d.path()).unwrap();
    fs::write(d.path().join("superblock.b"), b"theirs").unwrap();
    let r = init(d.path());
    let kept = fs::read(d.path().join("superblock.b")).map(|b| b == b"theirs").unwrap_or(false);
    println!("init: {:?}, theirs kept: {}", r.as_ref().err().map(|e| format!("{e:?}")), kept);
    assert!(matches!(r, Err(OpenError::AlreadyInitialized)) && kept);
}
