//! The node files beside the superblock, as C++ writes them: `io_fence` (AFR-R-49) and `role`
//! (docs/MIGRATION_FAIL_CLOSED.md 4.3).

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::crc32c::crc32c;
use crate::shard::OpenError;
use crate::wal::sync_dir;

const FENCE_MAGIC: &[u8; 8] = b"SNCIOF01";
const PRIMARY: &[u8] = b"primary\n";

fn read(dir: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    match fs::read(dir.join(name)) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        r => r.map(Some),
    }
}

/// Written whole and synced, then renamed into place.
fn put(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let tmp = dir.join(format!("{name}.tmp"));
    let mut f = File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(&tmp, dir.join(name))?;
    sync_dir(dir)
}

fn files(dir: &Path) -> io::Result<Vec<std::path::PathBuf>> {
    let mut v = Vec::new();
    match fs::read_dir(dir.join("wal")) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        r => {
            for stream in r? {
                for f in fs::read_dir(stream?.path())? {
                    v.push(f?.path());
                }
            }
        }
    }
    Ok(v)
}

/// Waits until no earlier process has I/O in flight on a WAL file: C++ locks each file for its ring, and the kernel
/// keeps the lock until that I/O ends, even after the process died. Rust writes with plain system calls, which cannot
/// outlive the process, so the directory lock already covers its own files.
pub fn fence_start(dir: &Path, wait: Duration) -> Result<(), OpenError> {
    let files = files(dir)?;
    match read(dir, "io_fence")? {
        Some(b) => {
            if b.len() != 12 || &b[..8] != FENCE_MAGIC || b[8..] != crc32c(FENCE_MAGIC).to_le_bytes() {
                return Err(OpenError::Corrupt("damaged io_fence".into()));
            }
        }
        None if !files.is_empty() => {
            return Err(OpenError::Unsupported("a WAL last written by a build without I/O fencing (AFR-R-49)".into()));
        }
        None => put(dir, "io_fence", &[&FENCE_MAGIC[..], &crc32c(FENCE_MAGIC).to_le_bytes()].concat())?,
    }
    let end = Instant::now() + wait;
    for path in files {
        let f = File::open(&path)?;
        while let Err(e) = f.try_lock() {
            match e {
                TryLockError::Error(e) if e.kind() != ErrorKind::Interrupted => return Err(e.into()),
                _ if Instant::now() >= end => {
                    return Err(OpenError::Unsupported(format!(
                        "{} is still locked: an earlier process's I/O has not finished (AFR-R-49)",
                        path.display()
                    )));
                }
                _ => sleep(Duration::from_millis(10)),
            }
        }
    }
    Ok(())
}

pub fn write_primary(dir: &Path) -> io::Result<()> {
    put(dir, "role", PRIMARY)
}

/// Whether the directory is a primary's own. Standbys are a later stage, and a missing or unreadable role may hide one.
pub fn is_primary(dir: &Path) -> io::Result<bool> {
    Ok(read(dir, "role")?.is_some_and(|r| r == PRIMARY))
}

/// No role, or a primary's: init may run.
pub fn may_become_primary(dir: &Path) -> io::Result<bool> {
    Ok(read(dir, "role")?.is_none_or(|r| r == PRIMARY))
}

/// What init made, for one that is undone.
pub fn remove(dir: &Path) {
    for n in ["role", "io_fence"] {
        let _ = fs::remove_file(dir.join(n));
    }
}
