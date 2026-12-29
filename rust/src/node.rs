//! The node files beside the superblock, as C++ writes them: `io_fence` (AFR-R-49), `role`
//! (docs/MIGRATION_FAIL_CLOSED.md 4.3) and `history` (AFR-R-33).

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::crc32c::crc32c;
use crate::id::le64;
use crate::shard::OpenError;
use crate::space::random_uuid;
use crate::wal::{fault, not_a, sync_dir};

const FENCE_MAGIC: &[u8; 8] = b"SNCIOF01";
const HISTORY_MAGIC: &[u8; 8] = b"SNCHIST1";
const HISTORY_HEAD: usize = 32;
const HISTORY_STREAMS: usize = 65536;
const PRIMARY: &[u8] = b"primary\n";

fn damaged(path: &Path) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, format!("damaged {}", path.display()))
}

fn fence(dir: &Path) -> io::Result<Option<Vec<u8>>> {
    let path = dir.join("io_fence");
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_dir() => Err(damaged(&path)),
        Ok(m) if !m.is_file() => Err(not_a("regular file", &path, m.file_type())),
        r => r.and_then(|_| fs::read(path)).map(Some),
    }
}

/// `e` as C++ reports it: what failed, and the number alone.
pub(crate) fn failed(what: &str, path: &Path) -> impl Fn(io::Error) -> io::Error {
    let what = format!("{what} {}", path.display());
    move |e| io::Error::new(e.kind(), format!("{what} (os error {})", e.raw_os_error().unwrap_or(0)))
}

/// Written whole and synced, then renamed into place.
pub(crate) fn put(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let tmp = dir.join(format!("{name}.tmp"));
    let write = || -> io::Result<()> {
        fault("file-write")?;
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    write().map_err(failed("cannot write", &tmp))?;
    fault("file-rename").and_then(|_| fs::rename(&tmp, dir.join(name))).map_err(failed("cannot rename", &tmp))?;
    sync_dir(dir)
}

/// Every file two levels below, whatever its name: recovery judges the names, after the superblock.
fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let list = |d: &Path| -> io::Result<Vec<PathBuf>> {
        match fs::symlink_metadata(d) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Ok(m) if !m.is_dir() => Err(not_a("directory", d, m.file_type())),
            m => m.and_then(|_| fs::read_dir(d)?.map(|e| Ok(e?.path())).collect()),
        }
    };
    let mut v = Vec::new();
    for s in list(&dir.join("wal"))? {
        for f in list(&s)? {
            let is = fs::symlink_metadata(&f)?.file_type();
            if !is.is_file() {
                return Err(not_a("regular file", &f, is));
            }
            v.push(f);
        }
    }
    Ok(v)
}

/// Waits until no earlier process has I/O in flight on a WAL file: C++ locks each file for its ring, and the kernel
/// keeps the lock until that I/O ends, even after the process died. Rust writes with plain system calls, which cannot
/// outlive the process, so the directory lock already covers its own files.
/// Whether the record is there; without one there is no WAL file either, unless `adopt`: the operator says that the
/// kernel rebooted since whoever wrote them (Rule Q).
pub fn fence_wait(dir: &Path, wait: Duration, adopt: bool) -> Result<bool, OpenError> {
    let files = files(dir)?;
    let fence = fence(dir)?;
    match &fence {
        Some(b) => {
            if b.len() != 12 || &b[..8] != FENCE_MAGIC || b[8..] != crc32c(FENCE_MAGIC).to_le_bytes() {
                return Err(damaged(&dir.join("io_fence")).into());
            }
        }
        None if !files.is_empty() && !adopt => {
            return Err(OpenError::Unsupported(
                "this data directory was last written by a binary without I/O fencing (AFR-R-49): start it once with \
                 --io-fence-adopt, only after the machine's kernel has rebooted since that binary last ran \
                 (docs/AFR_R49_FIX_DESIGN.md, Rule Q)"
                    .into(),
            ));
        }
        None => {}
    }
    let end = Instant::now() + wait;
    for path in files {
        let f = File::open(&path)?;
        while let Err(e) = f.try_lock() {
            match e {
                TryLockError::Error(e) if e.kind() != ErrorKind::Interrupted => return Err(e.into()),
                _ if Instant::now() >= end => {
                    return Err(OpenError::Unsupported(format!(
                        "file still locked after {} ms: {}; an earlier process's I/O has not finished (AFR-R-49)",
                        wait.as_millis(),
                        path.display()
                    )));
                }
                _ => sleep(Duration::from_millis(10)),
            }
        }
    }
    Ok(fence.is_some())
}

pub fn write_fence(dir: &Path, adopt: bool) -> io::Result<()> {
    if adopt {
        eprintln!(
            "snc: --io-fence-adopt: operator confirmed a kernel reboot since the last unfenced writer of {}",
            dir.display()
        );
    }
    put(dir, "io_fence", &[&FENCE_MAGIC[..], &crc32c(FENCE_MAGIC).to_le_bytes()].concat())
}

pub fn write_primary(dir: &Path) -> io::Result<()> {
    put(dir, "role", PRIMARY)
}

/// Through a link too, as in C++. What cannot be read is empty.
fn role(dir: &Path) -> Option<Vec<u8>> {
    match fs::read(dir.join("role")) {
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        r => Some(r.unwrap_or_default()),
    }
}

/// Whether the directory is a primary's own. Standbys are a later stage, and a missing or unreadable role may hide one.
pub fn is_primary(dir: &Path) -> bool {
    role(dir).is_some_and(|r| r == PRIMARY)
}

/// No role, or a primary's: init may run.
pub fn may_become_primary(dir: &Path) -> bool {
    role(dir).is_none_or(|r| r == PRIMARY)
}

/// What init made, for one that is undone.
pub fn remove(dir: &Path) {
    for n in ["role", "io_fence"] {
        let _ = fs::remove_file(dir.join(n));
    }
}

/// Which line of WAL a directory continues: its random ID, and for each stream the last LSN of a dropped group that
/// ID already answers for (docs/formats/SMALL_FILES.md).
type History = ([u8; 16], Vec<u64>);

/// The file, or what is wrong with it. One that opens and cannot be read is an error: it may well be good.
pub fn read_history(dir: &Path) -> io::Result<Result<History, &'static str>> {
    let path = dir.join("history");
    let file = match File::open(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Err("no")),
        Err(_) => return Ok(Err("a damaged")),
        Ok(f) => f,
    };
    let mut b = Vec::new();
    let most = HISTORY_HEAD + 8 * HISTORY_STREAMS + 4;
    file.take(most as u64 + 1).read_to_end(&mut b).map_err(failed("read failed:", &path))?;
    Ok(parse_history(&b).ok_or("a damaged"))
}

fn parse_history(b: &[u8]) -> Option<History> {
    let (body, crc) = b.split_last_chunk::<4>()?;
    let n = u32::from_le_bytes(body.get(24..28)?.try_into().unwrap()) as usize;
    let ok = body.len() == HISTORY_HEAD + 8 * n
        && n <= HISTORY_STREAMS
        && &body[..8] == HISTORY_MAGIC
        && *crc == crc32c(body).to_le_bytes();
    ok.then(|| {
        (body[8..24].try_into().unwrap(), body[HISTORY_HEAD..].as_chunks::<8>().0.iter().map(|l| le64(l)).collect())
    })
}

fn write_history(dir: &Path, (id, forked): &History) -> io::Result<()> {
    let mut b = [&HISTORY_MAGIC[..], id, &(forked.len() as u32).to_le_bytes(), &[0; 4]].concat();
    b.extend(forked.iter().flat_map(|l| l.to_le_bytes()));
    b.extend(crc32c(&b).to_le_bytes());
    put(dir, "history", &b)
}

/// A primary's history, durable before its first WAL write. A standby may hold what recovery dropped here, so a group
/// dropped and not yet answered for takes a new ID, as does a missing or damaged file. `found`: from
/// `read_history`, before the start changed anything. `ends`: each stream's last hole and next LSN.
pub fn open_history(
    dir: &Path,
    found: Result<History, &'static str>,
    fresh: bool,
    remapped: bool,
    ends: &[(u64, u64)],
) -> io::Result<()> {
    let lost = found.as_ref().err().copied();
    let (mut id, mut forked) = found.unwrap_or_default();
    // A stream that starts over gives these LSNs out again.
    let mut changed = false;
    for (s, through) in forked.iter_mut().enumerate() {
        if *through != 0 && *through >= ends.get(s).map_or(1, |e| e.1) {
            (*through, changed) = (0, true);
        }
    }
    let dropped = (0..ends.len()).rfind(|&s| ends[s].0 > forked.get(s).copied().unwrap_or(0));
    if lost.is_some() || dropped.is_some() || remapped {
        id = random_uuid()?;
        forked.resize(forked.len().max(ends.iter().rposition(|e| e.0 != 0).map_or(0, |s| s + 1)), 0);
        forked.iter_mut().zip(ends).for_each(|(through, e)| *through = e.0.max(*through));
        changed = true;
    }
    if changed {
        write_history(dir, &(id, forked))?;
    }
    if let Some(s) = dropped {
        eprintln!(
            "snc: recovery dropped an incomplete atomic group (stream {s}, LSN {}): new history; its standbys must be \
             reseeded (AFR-R-33)",
            ends[s].0
        );
    } else if remapped {
        eprintln!("snc: the shard count changed: new history; its standbys must be reseeded");
    } else if let Some(what) = lost.filter(|_| !fresh) {
        eprintln!("snc: {what} history file: new history; its standbys must be reseeded (AFR-R-33)");
    }
    Ok(())
}
