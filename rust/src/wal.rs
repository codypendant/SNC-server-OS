//! The persistent format boundary: WAL bytes, format 3 (spec section 12, C++ include/snc/wal_format.h),
//! the segment writer, and the stream scan. The open durability contract (D-02, D-06, R-23,
//! O-FLOOR) would change what lives here and nothing above it.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::crc32c::crc32c;
use crate::id::{ObjectId, le64};
use crate::shard::OpenError;
use crate::sys;

pub const BLOCK: usize = 4096;
pub const FORMAT: u16 = 3;
pub const MAX_SHARDS: u16 = 256;
const MAGIC: &[u8; 8] = b"SNCWAL01";
pub(crate) const FILE_HEADER: usize = 48;
pub const RECORD_HEADER: usize = 56;
const FRAME: usize = 72;
pub const MAX_PAYLOAD: usize = 1 << 20;
/// Most bytes one flush writes before its sync, its two frames included.
pub const MAX_FLUSH: usize = 2 << 20;
/// Records enough to flush without waiting for more.
const FLUSH_BYTES: usize = 64 << 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u16)]
pub enum RecType {
    Create = 1,
    Update = 2,
    Delete = 3,
    /// An object in a checkpoint part, never in a log.
    Image = 5,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Record<'a> {
    pub lsn: u64,
    pub rec_type: RecType,
    pub type_id: u32,
    pub id: ObjectId,
    pub version: u64,
    pub schema_ver: u16,
    /// The next record belongs to the same atomic group: recovery keeps both or neither.
    pub group_next: bool,
    pub payload: &'a [u8],
}

pub const fn record_size(payload_len: usize) -> usize {
    (RECORD_HEADER + payload_len + 7) & !7
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// Writes `r` into the front of `out`, which must hold `record_size`; returns that size.
pub fn encode(r: &Record, out: &mut [u8]) -> usize {
    let total = record_size(r.payload.len());
    let out = &mut out[..total];
    out[4..8].copy_from_slice(&(total as u32).to_le_bytes());
    out[8..16].copy_from_slice(&r.lsn.to_le_bytes());
    out[16..18].copy_from_slice(&(r.rec_type as u16).to_le_bytes());
    out[18..20].copy_from_slice(&(if r.group_next { GROUP_NEXT } else { 0 }).to_le_bytes());
    out[20..24].copy_from_slice(&r.type_id.to_le_bytes());
    out[24..40].copy_from_slice(&r.id.to_bytes());
    out[40..48].copy_from_slice(&r.version.to_le_bytes());
    out[48..50].copy_from_slice(&r.schema_ver.to_le_bytes());
    out[50..52].fill(0);
    out[52..56].copy_from_slice(&(r.payload.len() as u32).to_le_bytes());
    out[RECORD_HEADER..RECORD_HEADER + r.payload.len()].copy_from_slice(r.payload);
    out[RECORD_HEADER + r.payload.len()..].fill(0);
    let crc = crc32c(&out[4..]);
    out[..4].copy_from_slice(&crc.to_le_bytes());
    total
}

/// `kRecGroupNext`, the one flag there is.
const GROUP_NEXT: u16 = 1;

/// What the header of a record claims: its size, and whether its atomic group goes on.
pub(crate) fn claimed(h: &[u8]) -> Option<(usize, bool)> {
    let (total, payload_len) = (u32_at(h, 4) as usize, u32_at(h, 52) as usize);
    let sound = payload_len <= MAX_PAYLOAD && record_size(payload_len) == total;
    sound.then_some((total, u16_at(h, 18) & GROUP_NEXT != 0))
}

/// The size of the self-validating record (C3) at the front of `b`, of any type and flags.
pub(crate) fn whole(b: &[u8]) -> Option<usize> {
    if b.len() < RECORD_HEADER {
        return None;
    }
    let (total, _) = claimed(b).filter(|(total, _)| *total <= b.len())?;
    (crc32c(&b[4..total]) == u32_at(b, 0)).then_some(total)
}

/// The record at the front of `b`, and its size.
pub fn decode(b: &[u8]) -> Option<(Record<'_>, usize)> {
    let total = whole(b)?;
    let payload_len = u32_at(b, 52) as usize;
    let rec_type = match u16_at(b, 16) {
        1 => RecType::Create,
        2 => RecType::Update,
        3 => RecType::Delete,
        5 => RecType::Image,
        _ => return None,
    };
    let flags = u16_at(b, 18);
    if flags & !GROUP_NEXT != 0 {
        return None;
    }
    let r = Record {
        lsn: le64(&b[8..]),
        rec_type,
        type_id: u32_at(b, 20),
        id: ObjectId::from_bytes(&b[24..40]),
        version: le64(&b[40..]),
        schema_ver: u16_at(b, 48),
        group_next: flags == GROUP_NEXT,
        payload: &b[RECORD_HEADER..RECORD_HEADER + payload_len],
    };
    Some((r, total))
}

/// `nonce`: a checkpoint part has its sequence there.
pub(crate) fn file_header(
    magic: &[u8; 8],
    stream: u16,
    first_lsn: u64,
    uuid: &[u8; 16],
    nonce: u64,
) -> [u8; FILE_HEADER] {
    let mut h = [0u8; FILE_HEADER];
    h[..8].copy_from_slice(magic);
    h[8..10].copy_from_slice(&FORMAT.to_le_bytes());
    h[10..12].copy_from_slice(&stream.to_le_bytes());
    h[16..24].copy_from_slice(&nonce.to_le_bytes());
    h[24..32].copy_from_slice(&first_lsn.to_le_bytes());
    h[32..48].copy_from_slice(uuid);
    let crc = crc32c(&h);
    h[12..16].copy_from_slice(&crc.to_le_bytes());
    h
}

/// (first LSN, nonce) of a valid header.
pub(crate) fn header_ok(magic: &[u8; 8], b: &[u8], stream: u16, uuid: &[u8; 16]) -> Option<(u64, u64)> {
    let mut h: [u8; FILE_HEADER] = b.get(..FILE_HEADER)?.try_into().ok()?;
    let crc = u32_at(&h, 12);
    h[12..16].fill(0);
    let ok = &h[..8] == magic
        && u16_at(&h, 8) == FORMAT
        && u16_at(&h, 10) == stream
        && &h[32..48] == uuid
        && crc32c(&h) == crc;
    ok.then(|| (le64(&h[24..]), le64(&h[16..])))
}

/// The format of an undamaged segment header, whatever segment it is for.
fn header(b: &[u8]) -> Option<u16> {
    let mut h: [u8; FILE_HEADER] = b.get(..FILE_HEADER)?.try_into().ok()?;
    let crc = u32_at(&h, 12);
    h[12..16].fill(0);
    (&h[..8] == MAGIC && crc32c(&h) == crc).then(|| u16_at(&h, 8))
}

/// A header of another format, valid otherwise (R-32): its format.
fn other_format(b: &[u8]) -> Option<u16> {
    header(b).filter(|&f| f != FORMAT)
}

pub fn stream_dir(dir: &Path, stream: u16) -> PathBuf {
    dir.join("wal").join(format!("s{stream:03}"))
}

pub(crate) fn segment_path(dir: &Path, stream: u16, first_lsn: u64) -> PathBuf {
    stream_dir(dir, stream).join(format!("{first_lsn:016x}.wal"))
}

/// First LSNs of the stream's segments, ascending. Any other name is damage (`InvalidData`): a renamed segment
/// would otherwise read as an empty log. `spare.tmp` is not one (`named_spare`).
pub fn segments(dir: &Path, stream: u16) -> io::Result<Vec<u64>> {
    let mut v = Vec::new();
    for e in fs::read_dir(stream_dir(dir, stream))? {
        let e = e?;
        let name = e.file_name();
        if name == "spare.tmp" {
            continue; // before any look at it: it may get its name at this moment
        }
        if !e.file_type()?.is_file() {
            return Err(not_a("regular file", &e.path(), e.file_type()?));
        }
        let lsn = name.to_str().and_then(|n| n.strip_suffix(".wal")).and_then(|h| u64::from_str_radix(h, 16).ok());
        match lsn {
            Some(lsn) if e.path() == segment_path(dir, stream, lsn) => v.push(lsn),
            _ => {
                let (dir, name) = (stream_dir(dir, stream), name.display());
                return Err(damage(format!("unknown entry in WAL stream directory {}: {name}", dir.display())));
            }
        }
    }
    v.sort_unstable();
    Ok(v)
}

fn all_zero(f: &File, mut at: u64) -> io::Result<bool> {
    let mut buf = vec![0; 1 << 20];
    while let Some(data) = sys::next_data(f, at) {
        match f.read_at(&mut buf, data) {
            Ok(0) => break,
            Ok(n) if buf[..n].iter().any(|&b| b != 0) => return Ok(false),
            Ok(n) => at = data + n as u64,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

fn spare_path(dir: &Path, stream: u16) -> PathBuf {
    stream_dir(dir, stream).join("spare.tmp")
}

/// The first LSN of the segment that `spare.tmp` was taken for, None if it was not taken. C++ writes the header before
/// it renames the file, so a crash can leave one with a name to come. Records follow only after the rename: other data
/// is damage.
pub fn named_spare(dir: &Path, stream: u16, uuid: &[u8; 16]) -> io::Result<Option<u64>> {
    let path = spare_path(dir, stream);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        m => {
            let is = m?.file_type();
            if !is.is_file() {
                return Err(not_a("regular file", &path, is));
            }
        }
    }
    let f = File::open(&path)?;
    // Asked before the first read, which would bring zeros into the page cache that count as data.
    if sys::next_data(&f, 0).is_none() {
        return Ok(None);
    }
    let mut h = Vec::new();
    (&f).take(FILE_HEADER as u64).read_to_end(&mut h)?;
    if let Some((first, _)) = header_ok(MAGIC, &h, stream, uuid).filter(|&(first, _)| first != 0) {
        let to = segment_path(dir, stream, first);
        return match fs::symlink_metadata(&to) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Some(first)),
            Err(e) => Err(e),
            Ok(_) => Err(damage(format!("WAL spare names an existing segment: {}", to.display()))),
        };
    }
    let bad = |what: &str| Err(damage(format!("WAL spare {what}: {}", path.display())));
    if header(&h).is_some() {
        return bad("has a header for another stream, space or format");
    }
    if all_zero(&f, BLOCK as u64)? { Ok(None) } else { bad("holds data but no valid header") }
}

/// Gives every named spare its name, once all of them are known to be good.
pub(crate) fn adopt_spares(dir: &Path, uuid: &[u8; 16]) -> io::Result<()> {
    let named = |s| Ok(named_spare(dir, s, uuid)?.map(|first| (s, first)));
    let all: Vec<_> = streams(dir)?.into_iter().map(named).collect::<io::Result<_>>()?;
    for (s, first) in all.into_iter().flatten() {
        fs::rename(spare_path(dir, s), segment_path(dir, s, first)).map_err(context("adopt WAL spare"))?;
        sync_dir(&stream_dir(dir, s))?;
    }
    Ok(())
}

/// A link would lead out of the locked directory, into a log another engine may be writing.
pub fn is_real_dir(path: &Path) -> io::Result<bool> {
    Ok(fs::symlink_metadata(path)?.is_dir())
}

/// The streams `dir` has, ascending. Another name could be a renamed one, whose records recovery would miss.
pub fn streams(dir: &Path) -> io::Result<Vec<u16>> {
    let real = |p: &Path| match fs::symlink_metadata(p) {
        Err(e) if e.kind() == ErrorKind::NotFound => Err(damage(format!("missing: {}", p.display()))),
        m => {
            let is = m?.file_type();
            if is.is_dir() { Ok(()) } else { Err(not_a("directory", p, is)) }
        }
    };
    let mut v = Vec::new();
    real(&dir.join("wal"))?;
    for e in fs::read_dir(dir.join("wal"))? {
        let p = e?.path();
        let id = p.file_name().and_then(|n| n.to_str()?.strip_prefix('s')?.parse().ok());
        match id {
            Some(id) if id < MAX_SHARDS && p == stream_dir(dir, id) => {
                real(&p)?;
                v.push(id);
            }
            _ => {
                real(&p)?;
                return Err(damage(format!("unknown entry in WAL directory: {}", p.file_name().unwrap().display())));
            }
        }
    }
    v.sort_unstable();
    Ok(v)
}

/// As C++ says that `path` is of the wrong kind.
pub(crate) fn not_a(want: &str, path: &Path, is: fs::FileType) -> io::Error {
    let or_dir = if is.is_file() || is.is_dir() { "" } else { " or directory" };
    let want = if or_dir.is_empty() { want } else { "regular file" };
    damage(format!("not a {want}{or_dir}: {}", path.display()))
}

fn damage(m: String) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, m)
}

/// What recovery read may still be only in the page cache after a process crash: it becomes
/// durable here before it counts as acknowledged state. A failure stops the process (C7).
pub fn sync_segments(dir: &Path, stream: u16) {
    let all = segments(dir, stream)
        .and_then(|segs| segs.iter().try_for_each(|&first| File::open(segment_path(dir, stream, first))?.sync_all()));
    if let Err(e) = all {
        fatal("syncing recovered WAL segments", e);
    }
}

/// Removes a stream no checkpoint needs. A power cut may keep any directory change not yet synced, so each removal is
/// durable before the next: what is left is always a log without a gap (rule L).
pub(crate) fn remove_stream(dir: &Path, stream: u16) -> io::Result<()> {
    let sdir = stream_dir(dir, stream);
    let files = segments(dir, stream)?.into_iter().map(|first| segment_path(dir, stream, first));
    for path in files.chain([spare_path(dir, stream)]) {
        match fault("stream-remove").and_then(|_| fs::remove_file(path)) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            r => r.and_then(|_| sync_dir(&sdir))?,
        }
    }
    fault("stream-remove").and_then(|_| fs::remove_dir(&sdir))?;
    sync_dir(&dir.join("wal"))
}

/// "" is the parent of a relative name.
pub fn sync_dir(path: &Path) -> io::Result<()> {
    fault("sync-dir")?;
    File::open(if path.as_os_str().is_empty() { Path::new(".") } else { path })?.sync_all()
}

/// Each directory made is durable in its parent before the next one.
pub fn make_dirs(dir: &Path) -> io::Result<()> {
    let mut at = PathBuf::new();
    for name in dir.components() {
        at.push(name);
        match fs::create_dir(&at) {
            Ok(()) => sync_dir(at.parent().unwrap_or(Path::new("/")))?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub struct ScanEnd {
    /// The LSN the stream continues with.
    pub next_lsn: u64,
    pub torn_tails: u64,
    /// The highest mint lease of any record's ID.
    pub max_lease: u64,
    /// The last LSN of a group cut off before its last record, 0 if there is none.
    pub hole: u64,
    /// The checksum of the last record, 0 if none was read.
    pub last_crc: u32,
}

impl ScanEnd {
    pub fn empty() -> ScanEnd {
        ScanEnd { next_lsn: 1, torn_tails: 0, max_lease: 0, hole: 0, last_crc: 0 }
    }
}

/// The first segment recovery reads, as an index into `segs`: those before a later real one that begins at or before
/// `from` are covered by the checkpoint. A stray under a segment's name covers nothing (AFR-R-48).
fn first_needed(dir: &Path, stream: u16, uuid: &[u8; 16], segs: &[u64], from: u64) -> io::Result<usize> {
    for i in (1..segs.len()).rev().filter(|&i| segs[i] <= from) {
        if is_segment(dir, stream, uuid, segs[i])? {
            return Ok(i);
        }
    }
    Ok(0)
}

fn is_segment(dir: &Path, stream: u16, uuid: &[u8; 16], first: u64) -> io::Result<bool> {
    let mut h = Vec::new();
    File::open(segment_path(dir, stream, first))?.take(FILE_HEADER as u64).read_to_end(&mut h)?;
    Ok(header_ok(MAGIC, &h, stream, uuid).is_some_and(|(f, _)| f == first))
}

/// Deletes the segments whose records are all below `start`, where the replay begins, and counts them. Of those, the
/// newest `most` stay that have a record from LSN `keep` on: a standby may want them. Only a real segment ends the one
/// before it (AFR-R-48). Each removal is durable before the next, so what a power cut leaves has no gap that rule L would
/// refuse; only a stray does, as in C++. One that cannot be removed waits for the next checkpoint, with those behind it.
/// `all`: that is an error, and recovery has read the stream, so any file after it will do: the last may be all zero,
/// which a start cut short leaves in place of the real one.
pub(crate) fn reclaim(
    dir: &Path,
    stream: u16,
    uuid: &[u8; 16],
    start: u64,
    (keep, most): (u64, usize),
    all: bool,
) -> io::Result<u64> {
    let segs = segments(dir, stream)?;
    let below = segs.windows(2).filter(|p| p[1] <= start);
    let go = below.clone().count() - below.clone().filter(|p| p[1] > keep).count().min(most);
    let mut deleted = 0;
    for pair in below.take(go) {
        if all || is_segment(dir, stream, uuid, pair[1])? {
            match fault("reclaim").and_then(|_| fs::remove_file(segment_path(dir, stream, pair[0]))) {
                Err(_) if !all => break,
                r => r?,
            }
            sync_dir(&stream_dir(dir, stream))?;
            deleted += 1;
        }
    }
    Ok(deleted)
}

/// Delivers the stream's records from LSN `from` on (1 without a checkpoint) in LSN order, an atomic group only once its last record is read: one cut off is
/// dropped, and its LSNs are not given out again. A segment ends at its first record that is invalid, out of sequence,
/// or a zero block (spec "End of log"). What follows that end must be what one flush can leave behind; a gap between
/// segments is refused too. A read error is an I/O error, never an end of log.
pub fn scan(
    dir: &Path,
    stream: u16,
    uuid: &[u8; 16],
    from: u64,
    mut f: impl FnMut(&Record),
) -> Result<ScanEnd, OpenError> {
    let corrupt = |m: String| Err(OpenError::Storage(m));
    let mut segs = segments(dir, stream)?;
    segs.drain(..first_needed(dir, stream, uuid, &segs, from)?);
    let mut expected = segs.first().map_or(from, |&first| first.min(from));
    let mut torn_tails = 0;
    let mut max_lease = 0;
    let mut hole = 0;
    let mut last_crc = 0;
    for (i, &first) in segs.iter().enumerate() {
        let path = segment_path(dir, stream, first);
        let buf = fs::read(&path).map_err(context(&format!("cannot read WAL segment {}", path.display())))?;
        let Some((first_lsn, nonce)) =
            header_ok(MAGIC, &buf, stream, uuid).filter(|&(l, _)| l == first && buf.len() >= BLOCK)
        else {
            if i + 1 == segs.len() && first == expected && first >= from && buf.iter().all(|&b| b == 0) {
                break; // the newest segment's creation was cut short
            }
            if let Some(v) = other_format(&buf) {
                return corrupt(format!(
                    "WAL segment has format {v}, this build reads only {FORMAT}: {}",
                    path.display()
                ));
            }
            return corrupt(format!("bad WAL segment header: {}", path.display()));
        };
        if first_lsn != expected {
            let what = if i == 0 { "WAL missing records before" } else { "WAL gap before segment (spec C4):" };
            return corrupt(format!("{what} {}", path.display()));
        }
        let mut off = BLOCK;
        let mut group = Vec::new();
        while off < buf.len() {
            let b = &buf[off..];
            if frame(b).is_some() {
                off += FRAME;
            } else if let Some(len) = whole(b) {
                if le64(&b[8..]) != expected {
                    torn_tails += 1;
                    break;
                }
                let Some((r, _)) = decode(b).filter(|(r, _)| r.rec_type != RecType::Image) else {
                    return Err(OpenError::Unsupported(format!(
                        "{}: the record for LSN {expected} at offset {off} has a type or flags this build does not read",
                        path.display()
                    )));
                };
                expected += 1;
                last_crc = u32_at(b, 0);
                off += len;
                let last = !r.group_next;
                group.push(r);
                if last {
                    for r in group.drain(..).filter(|r| r.lsn >= from) {
                        max_lease = max_lease.max(r.id.lease());
                        f(&r);
                    }
                }
            } else {
                let block_end = ((off / BLOCK + 1) * BLOCK).min(buf.len());
                if buf[off..block_end].iter().any(|&b| b != 0) {
                    torn_tails += 1;
                    break;
                }
                if off.is_multiple_of(BLOCK) {
                    break;
                }
                off = block_end; // padding after a flush: the next one opened this block with its frame (AFR-R-66)
                if frame(&buf[off..]).is_none_or(|f| f.nonce != nonce) {
                    let end = (off + BLOCK).min(buf.len());
                    torn_tails += u64::from(buf[off..end].iter().any(|&b| b != 0));
                    break;
                }
            }
        }
        if let Some(r) = group.last() {
            hole = r.lsn;
        }
        // AFR-D-02 5.2 step 1: one flush in flight, so a frame of this segment whose flush starts
        // above the end proves the missing records were acknowledged. The whole segment is
        // searched: the walk can step over such a frame before it stops.
        let frames = |from: usize| {
            (from..buf.len().saturating_sub(FRAME - 1))
                .step_by(8)
                .filter_map(|at| Some((at, frame(&buf[at..]).filter(|f| f.nonce == nonce && f.last >= f.first)?)))
        };
        if let Some((at, f)) = frames(BLOCK).find(|(_, f)| f.first > expected) {
            return corrupt(format!(
                "acknowledged WAL records missing from LSN {expected} (frame for LSN {} at offset {at}): {}",
                f.first,
                path.display()
            ));
        }
        // Rule C (docs/RUST_STAGE2_DESIGN.md): nothing follows the flush the log ended in, and only its closing frame
        // is left to find. Both frames there: the walk stopped in the flush before, which was acknowledged. Only
        // frames count: a client's bytes can look like a record, but do not know the nonce.
        let mut ours = frames(off).filter(|(_, f)| f.first <= expected && expected <= f.last);
        if let Some((at, _)) = ours.next() {
            let after = (at + FRAME).next_multiple_of(BLOCK).min(buf.len());
            let more = ours.next().map(|(at, _)| at);
            if let Some(more) = more.or_else(|| Some(after + buf[after..].iter().position(|&b| b != 0)?)) {
                return corrupt(format!(
                    "acknowledged WAL records missing from LSN {expected} (a later flush at offset {more}): {}",
                    path.display()
                ));
            }
        }
    }
    Ok(ScanEnd { next_lsn: expected, torn_tails, max_lease, hole, last_crc })
}

/// Delivers every record from the segment that holds `from` on, up to `to`, with its LSN and whether its atomic group
/// goes on, of a log that is being written: all of these are durable. False: they are not all there any more, or `f`
/// wants no more.
pub(crate) fn read_range(
    dir: &Path,
    stream: u16,
    uuid: &[u8; 16],
    from: u64,
    to: u64,
    mut f: impl FnMut(&[u8], u64, bool) -> bool,
) -> bool {
    if from >= to {
        return true;
    }
    let Ok(segs) = segments(dir, stream) else { return false };
    let at = segs.partition_point(|&first| first <= from);
    let mut next = if at == 0 { return false } else { segs[at - 1] };
    let mut open = false;
    for &first in &segs[at - 1..] {
        let Ok(file) = File::open(segment_path(dir, stream, first)) else { return false };
        let mut w = Window { file, buf: Vec::new(), off: 0 };
        let head = w.at(0, FILE_HEADER);
        if first != next || open || header_ok(MAGIC, head, stream, uuid).is_none_or(|(l, _)| l != first) {
            return false;
        }
        let mut off = BLOCK;
        while next < to {
            if frame(w.at(off, FRAME)).is_some() {
                off += FRAME;
                continue;
            }
            let h = w.at(off, RECORD_HEADER);
            let size = if h.len() < RECORD_HEADER { None } else { claimed(h) }.map_or(0, |c| c.0);
            let r = w.at(off, size);
            if whole(r).is_some() && le64(&r[8..]) == next {
                open = u16_at(r, 18) & GROUP_NEXT != 0;
                if !f(r, next, open) {
                    return false;
                }
                (next, off) = (next + 1, off + size);
            } else if off.is_multiple_of(BLOCK) {
                break;
            } else {
                off = off.next_multiple_of(BLOCK); // the padding after a flush
            }
        }
        if next >= to {
            return true;
        }
    }
    false
}

/// A file, a part at a time.
struct Window {
    file: File,
    buf: Vec<u8>,
    /// Where `buf` begins in the file.
    off: usize,
}

impl Window {
    /// The `n` bytes at `at`, or fewer if the file ends or cannot be read. `at` never goes back.
    fn at(&mut self, at: usize, n: usize) -> &[u8] {
        if at + n > self.off + self.buf.len() {
            self.buf.drain(..(at - self.off).min(self.buf.len()));
            self.off = at;
            let _ = (&self.file)
                .seek(SeekFrom::Start((at + self.buf.len()) as u64))
                .and_then(|_| (&self.file).take(n.max(1 << 20) as u64).read_to_end(&mut self.buf));
        }
        let b = &self.buf[at - self.off..];
        &b[..n.min(b.len())]
    }
}

/// A flush frame (docs/AFR_D02_END_OF_LOG_DESIGN.md 5.1): opens and closes every flush; takes no
/// LSN, and readers skip it.
struct Frame {
    first: u64,
    last: u64,
    nonce: u64,
}

fn frame(b: &[u8]) -> Option<Frame> {
    let ok = b.len() >= FRAME
        && u32_at(b, 4) as usize == FRAME
        && u16_at(b, 16) == 6
        && u32_at(b, 52) == 16
        && crc32c(&b[4..FRAME]) == u32_at(b, 0);
    ok.then(|| Frame { first: le64(&b[8..]), last: le64(&b[56..]), nonce: le64(&b[64..]) })
}

fn encode_frame(f: &Frame, out: &mut [u8]) {
    let out = &mut out[..FRAME];
    out.fill(0);
    out[4..8].copy_from_slice(&(FRAME as u32).to_le_bytes());
    out[8..16].copy_from_slice(&f.first.to_le_bytes());
    out[16..18].copy_from_slice(&6u16.to_le_bytes());
    out[52..56].copy_from_slice(&16u32.to_le_bytes());
    out[56..64].copy_from_slice(&f.last.to_le_bytes());
    out[64..72].copy_from_slice(&f.nonce.to_le_bytes());
    let crc = crc32c(&out[4..]);
    out[..4].copy_from_slice(&crc.to_le_bytes());
}

/// Some filesystems (tmpfs) refuse O_DIRECT; the writer then falls back to buffered writes,
/// which the durability contract places outside every guarantee, and says so through `direct()`.
#[cfg(target_arch = "x86_64")]
const O_DIRECT: i32 = 0o40000;
#[cfg(target_arch = "aarch64")]
const O_DIRECT: i32 = 0o200000;

/// Records on their way to one flush, in a block-aligned buffer.
struct Batch {
    raw: Vec<u8>,
    start: usize,
    len: usize,
    first: u64,
    last: u64,
}

impl Batch {
    fn new() -> Batch {
        let raw = vec![0u8; MAX_FLUSH + 2 * BLOCK];
        let start = raw.as_ptr().align_offset(BLOCK);
        assert!(start < BLOCK);
        Batch { raw, start, len: 0, first: 0, last: 0 }
    }
}

/// The stream's files. After `open` only the sync thread uses them.
struct Segments {
    dir: PathBuf,
    stream: u16,
    uuid: [u8; 16],
    bytes: u64,
    file: File,
    direct: Arc<AtomicBool>,
    off: u64,
    nonce: u64,
    /// Makes the next segment ahead of time.
    next: Option<JoinHandle<Prepared>>,
}

impl Segments {
    fn prepare_next(&mut self) {
        let (dir, stream, bytes) = (self.dir.clone(), self.stream, self.bytes);
        let make = move || prepare(&dir, stream, bytes).unwrap_or_else(|e| fatal("preparing the next WAL segment", e));
        let spawned = thread::Builder::new().name("wal-spare".into()).spawn(make);
        self.next = Some(spawned.unwrap_or_else(|e| fatal("preparing the next WAL segment", e)));
    }

    /// Writes the batch block-padded at a block boundary and syncs it. Any write or sync error stops the process
    /// (C7): after a failed sync the state of the page cache is unknowable.
    fn flush(&mut self, b: &mut Batch) {
        let used = FRAME + b.len + FRAME;
        let padded = used.div_ceil(BLOCK) * BLOCK;
        if self.off + padded as u64 > self.bytes {
            let next = self.next.take().and_then(|t| t.join().ok()).expect("the next WAL segment");
            let (file, direct, nonce) = begin(&self.dir, self.stream, &self.uuid, b.first, next)
                .unwrap_or_else(|e| fatal("WAL segment rollover", e));
            (self.file, self.off, self.nonce) = (file, BLOCK as u64, nonce);
            self.direct.store(direct, Ordering::Relaxed);
            self.prepare_next();
        }
        let f = Frame { first: b.first, last: b.last, nonce: self.nonce };
        let buf = &mut b.raw[b.start..b.start + padded];
        encode_frame(&f, buf);
        encode_frame(&f, &mut buf[FRAME + b.len..]);
        buf[used..].fill(0);
        if let Err(e) = fault("wal-write").and_then(|_| self.file.write_all_at(buf, self.off)) {
            fatal("WAL write", e);
        }
        if let Err(e) = self.file.sync_data() {
            fatal("WAL sync", e);
        }
        self.off += padded as u64;
    }
}

impl Drop for Segments {
    fn drop(&mut self) {
        if let Some(t) = self.next.take() {
            let _ = t.join();
        }
    }
}

/// The records of a flush, behind `CHUNK_HEAD` free bytes for whoever sends them on.
pub(crate) struct Chunk {
    pub first: u64,
    pub last: u64,
    pub frame: Vec<u8>,
}

pub(crate) const CHUNK_HEAD: usize = 24;

/// Called on the sync thread after every flush.
pub type Notify = Box<dyn Fn() + Send>;

#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub active_bytes_peak: usize,
    /// Of every buffer.
    pub capacity: usize,
    pub flushes: u64,
    /// From handing a flush over to taking it in, as in C++: the mean moves an eighth of the way each time.
    pub flush_ewma_us: f64,
    pub flush_max_us: u64,
}

/// One stream's appender. Records are buffered; a flush hands them to the sync thread, one flush at a time, so
/// durability is a prefix (C2) and a crash tears at most one flush (C4).
pub struct Writer {
    uuid: [u8; 16],
    direct: Arc<AtomicBool>,
    active: Batch,
    /// Filled buffers that wait for the flush in flight, oldest first.
    full: VecDeque<Batch>,
    /// Record bytes in `full`.
    full_bytes: usize,
    /// When the first record of `active` was logged.
    since: Instant,
    /// An empty buffer for reuse.
    spare: Option<Batch>,
    next_lsn: u64,
    durable_lsn: u64,
    /// The checksum of record `next_lsn - 1`, 0 if unknown.
    pub(crate) last_crc: u32,
    /// A copy of each flush that began and was not asked for yet, for a standby. None: there is none.
    pub(crate) begun: Option<Vec<Chunk>>,
    /// The last record of `active` announced more of its group.
    group_open: bool,
    /// The start of the flush in flight.
    flushing: Option<Instant>,
    stats: Stats,
    /// None only while dropping.
    to_sync: Option<Sender<Batch>>,
    synced: Receiver<Batch>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    /// Starts a new segment at `next_lsn`. `segment_bytes` must leave room for one flush.
    pub fn open(
        dir: &Path,
        stream: u16,
        uuid: [u8; 16],
        next_lsn: u64,
        segment_bytes: u64,
        notify: Option<Notify>,
    ) -> io::Result<Writer> {
        assert!(segment_bytes >= (MAX_FLUSH + BLOCK) as u64 && segment_bytes.is_multiple_of(BLOCK as u64));
        let (file, direct, nonce) = new_segment(dir, stream, &uuid, next_lsn, segment_bytes)?;
        let direct = Arc::new(AtomicBool::new(direct));
        let mut segments = Segments {
            dir: dir.to_owned(),
            stream,
            uuid,
            bytes: segment_bytes,
            file,
            direct: direct.clone(),
            off: BLOCK as u64,
            nonce,
            next: None,
        };
        segments.prepare_next();
        let (to_sync, batches) = channel::<Batch>();
        let (done, synced) = channel();
        let thread = thread::Builder::new().name("wal-sync".into()).spawn(move || {
            for mut b in batches {
                segments.flush(&mut b);
                let _ = done.send(b);
                if let Some(notify) = &notify {
                    notify();
                }
            }
        })?;
        Ok(Writer {
            uuid,
            direct,
            active: Batch::new(),
            full: VecDeque::new(),
            full_bytes: 0,
            since: Instant::now(),
            spare: Some(Batch::new()),
            flushing: None,
            stats: Stats::default(),
            next_lsn,
            durable_lsn: next_lsn - 1,
            last_crc: 0,
            begun: None,
            group_open: false,
            to_sync: Some(to_sync),
            synced,
            thread: Some(thread),
        })
    }

    pub fn durable_lsn(&self) -> u64 {
        self.durable_lsn
    }

    pub fn next_lsn(&self) -> u64 {
        self.next_lsn
    }

    pub fn flushing(&self) -> Option<Instant> {
        self.flushing
    }

    pub fn stats(&self) -> Stats {
        let buffers = 1 + self.full.len() + usize::from(self.spare.is_some()) + usize::from(self.flushing.is_some());
        Stats { capacity: buffers * MAX_FLUSH, ..self.stats }
    }

    pub fn uuid(&self) -> [u8; 16] {
        self.uuid
    }

    pub fn direct(&self) -> bool {
        self.direct.load(Ordering::Relaxed)
    }

    /// Record bytes no flush has taken yet.
    pub fn active_bytes(&self) -> usize {
        self.full_bytes + self.active.len
    }

    /// Buffers a record with the next LSN and returns it. `group_rest`: the size of the records that follow in its
    /// atomic group, 0 for the last; they must be appended before the next flush. Admission (`Shard`) bounds what
    /// waits, not this.
    #[allow(clippy::too_many_arguments)]
    pub fn append(
        &mut self,
        rec_type: RecType,
        type_id: u32,
        id: ObjectId,
        version: u64,
        schema_ver: u16,
        payload: &[u8],
        group_rest: usize,
    ) -> u64 {
        let size = record_size(payload.len());
        let lsn = self.next_lsn;
        let to = self.room(size + group_rest);
        let r = Record { lsn, rec_type, type_id, id, version, schema_ver, group_next: group_rest > 0, payload };
        encode(&r, to);
        let crc = u32_at(to, 0);
        self.group_open = r.group_next;
        self.added(size, 1, crc);
        lsn
    }

    /// Buffers one atomic group of `n` records as it is, its first the next LSN; `crc`: its last record's.
    pub(crate) fn append_group(&mut self, group: &[u8], n: u64, crc: u32) {
        self.room(group.len())[..group.len()].copy_from_slice(group);
        self.added(group.len(), n, crc);
    }

    /// Where the next record goes, with `size` bytes free there.
    fn room(&mut self, size: usize) -> &mut [u8] {
        assert!(size <= MAX_FLUSH - 2 * FRAME);
        if self.active.len + size > MAX_FLUSH - 2 * FRAME {
            assert!(!self.group_open, "an atomic group larger than announced");
            let full = self.fresh();
            self.full_bytes += full.len;
            self.full.push_back(full);
        }
        let b = &mut self.active;
        if b.len == 0 {
            b.first = self.next_lsn;
            self.since = Instant::now();
        }
        &mut b.raw[b.start + FRAME + b.len..]
    }

    fn added(&mut self, size: usize, n: u64, crc: u32) {
        self.active.len += size;
        self.next_lsn += n;
        self.active.last = self.next_lsn - 1;
        self.last_crc = crc;
        self.stats.active_bytes_peak = self.stats.active_bytes_peak.max(self.full_bytes + self.active.len);
    }

    /// Takes the active buffer and leaves an empty one.
    fn fresh(&mut self) -> Batch {
        let empty = self.spare.take().unwrap_or_else(Batch::new);
        std::mem::replace(&mut self.active, empty)
    }

    /// Hands the oldest buffer to the sync thread. No flush may be in flight.
    fn start(&mut self) {
        assert!(self.flushing.is_none(), "one flush at a time");
        let b = self.full.pop_front().inspect(|b| self.full_bytes -= b.len).unwrap_or_else(|| {
            assert!(!self.group_open, "a flush inside an atomic group");
            self.fresh()
        });
        if let Some(all) = &mut self.begun {
            let records = &b.raw[b.start + FRAME..][..b.len];
            all.push(Chunk { first: b.first, last: b.last, frame: [&[0; CHUNK_HEAD][..], records].concat() });
        }
        self.flushing = Some(Instant::now());
        self.to_sync.as_ref().unwrap().send(b).expect("the WAL sync thread");
    }

    fn finished(&mut self, mut b: Batch) {
        self.durable_lsn = b.last;
        let us = self.flushing.take().map_or(0, |t| t.elapsed().as_micros() as u64);
        let s = &mut self.stats;
        s.flush_ewma_us += (us as f64 - s.flush_ewma_us) / if s.flushes == 0 { 1.0 } else { 8.0 };
        s.flush_max_us = s.flush_max_us.max(us);
        s.flushes += 1;
        b.len = 0;
        self.spare = Some(b);
    }

    /// Waits for the flush in flight, if there is one.
    fn finish(&mut self) {
        if self.flushing.is_some() {
            let b = self.synced.recv().expect("the WAL sync thread");
            self.finished(b);
        }
    }

    /// Takes in a finished flush, then starts the next once the oldest buffered record is `group` old or there is
    /// `FLUSH_BYTES` of them.
    pub fn poll(&mut self, group: Duration) {
        if let Ok(b) = self.synced.try_recv() {
            self.finished(b);
        }
        if self.gathering() && (self.active_bytes() >= FLUSH_BYTES || self.since.elapsed() >= group) {
            self.start();
        }
    }

    /// Records wait for `poll` to start their flush, not for one in flight to end.
    pub fn gathering(&self) -> bool {
        self.active_bytes() > 0 && self.flushing.is_none()
    }

    /// Makes every buffered record durable before it returns.
    pub fn flush(&mut self) {
        self.finish();
        while self.active_bytes() > 0 {
            self.start();
            self.finish();
        }
    }
}

impl Drop for Writer {
    /// Whoever holds the directory's lock must hold it until the last write has ended.
    fn drop(&mut self) {
        self.to_sync = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A file for a segment, and whether it takes direct I/O.
type Prepared = (File, bool);

/// `spare.tmp`: a segment without a header and a name, allocated and synced.
fn prepare(dir: &Path, stream: u16, bytes: u64) -> io::Result<Prepared> {
    let open = |flags| {
        let mut o = OpenOptions::new();
        o.read(true).write(true).create(true).truncate(true).custom_flags(flags).open(spare_path(dir, stream))
    };
    let (file, direct) = match open(O_DIRECT) {
        Ok(f) => (f, true),
        Err(e) if e.kind() == ErrorKind::InvalidInput => (open(0)?, false),
        Err(e) => return Err(e),
    };
    fault("set-len")
        // A failed attempt may keep the blocks it got, on a disk that has none to spare.
        .and_then(|_| sys::allocate(&file, bytes).or_else(|_| file.set_len(0).and_then(|_| file.set_len(bytes))))
        .map_err(context("segment sizing"))?;
    fault("spare-sync").and_then(|_| file.sync_all()).map_err(context("segment sizing"))?;
    Ok((file, direct))
}

/// Creates a segment at once.
pub(crate) fn new_segment(
    dir: &Path,
    stream: u16,
    uuid: &[u8; 16],
    first_lsn: u64,
    bytes: u64,
) -> io::Result<(File, bool, u64)> {
    begin(dir, stream, uuid, first_lsn, prepare(dir, stream, bytes)?)
}

/// Makes the prepared file the segment at `first_lsn`: renamed, the directory synced (C8), header written and synced,
/// before any record goes in. A leftover of the same name holds no valid record (the scan ended at its start) and is
/// replaced; the stream is at no moment without the name (rule E, docs/RUST_STAGE2_DESIGN.md).
fn begin(
    dir: &Path,
    stream: u16,
    uuid: &[u8; 16],
    first_lsn: u64,
    (file, direct): Prepared,
) -> io::Result<(File, bool, u64)> {
    fault("rename")
        .and_then(|_| fs::rename(spare_path(dir, stream), segment_path(dir, stream, first_lsn)))
        .map_err(context("segment rename"))?;
    fault("dir-sync").and_then(|_| sync_dir(&stream_dir(dir, stream))).map_err(context("segment directory sync"))?;
    let mut block = vec![0u8; 2 * BLOCK];
    let at = block.as_ptr().align_offset(BLOCK);
    let nonce = new_nonce()?;
    block[at..at + FILE_HEADER].copy_from_slice(&file_header(MAGIC, stream, first_lsn, uuid, nonce));
    fault("header-write")
        .and_then(|_| file.write_all_at(&block[at..at + BLOCK], 0))
        .map_err(context("segment header write"))?;
    fault("header-sync").and_then(|_| file.sync_all()).map_err(context("segment header sync"))?;
    Ok((file, direct, nonce))
}

fn new_nonce() -> io::Result<u64> {
    loop {
        let n = le64(&crate::space::random_uuid()?);
        if n != 0 {
            return Ok(n);
        }
    }
}

pub(crate) fn context(what: &str) -> impl FnOnce(io::Error) -> io::Error + '_ {
    move |e| io::Error::new(e.kind(), format!("{what}: {e}"))
}

/// Test builds only (`--features faults`): SNC_FAULT=POINT:N fails the N-th pass through POINT with EIO;
/// POINT:N:kill aborts the process there instead. `any` stands for every point but `wal-write`, the one of each flush.
#[cfg(feature = "faults")]
pub(crate) fn fault(point: &str) -> io::Result<()> {
    use std::sync::atomic::AtomicU64;
    static PASSES: AtomicU64 = AtomicU64::new(0);
    let spec = std::env::var("SNC_FAULT").unwrap_or_default();
    if spec == "trace" {
        println!("step {:?} {point}", thread::current().id());
    }
    let Some((_, n)) = spec.split_once(':').filter(|(p, _)| *p == point || (*p == "any" && point != "wal-write"))
    else {
        return Ok(());
    };
    let (n, kill) = n.split_once(':').map_or((n, false), |(n, k)| (n, k == "kill"));
    if PASSES.fetch_add(1, Ordering::Relaxed) + 1 != n.parse::<u64>().unwrap_or(0) {
        return Ok(());
    }
    eprintln!("snc: fault injected: {point} pass {n}");
    if kill {
        std::process::abort();
    }
    Err(io::Error::from_raw_os_error(5))
}

#[cfg(not(feature = "faults"))]
pub(crate) fn fault(_: &str) -> io::Result<()> {
    Ok(())
}

/// The system's words alone.
pub fn strerror(e: &io::Error) -> String {
    e.to_string().split(" (os error").next().unwrap().into()
}

/// An error as C++ prints it: with its number, or 0.
pub fn errno(e: &io::Error) -> String {
    let m = e.to_string();
    if m.contains("(os error ") { m.replace("(os error ", "(errno ") } else { m + " (errno 0)" }
}

pub fn fatal(what: &str, e: io::Error) -> ! {
    eprintln!("snc storage: {what} failed: {} (spec C7: fail-stop)", errno(&e));
    std::process::abort()
}

#[cfg(test)]
mod range;
#[cfg(test)]
mod tests {
    use super::*;

    fn rec(payload: &[u8]) -> Record<'_> {
        Record {
            lsn: 7,
            rec_type: RecType::Update,
            type_id: 256,
            id: ObjectId::new(1, 2),
            version: 3,
            schema_ver: 1,
            group_next: false,
            payload,
        }
    }

    #[test]
    fn a_segment_goes_once_the_next_one_begins_at_or_before_the_start() {
        let d = crate::testdir::TestDir::new("reclaim-edge");
        fs::create_dir_all(stream_dir(d.path(), 0)).unwrap();
        const NONE: (u64, usize) = (u64::MAX, 9);
        for (start, keep, left) in [
            (10, NONE, &[1, 11, 21][..]),
            (11, NONE, &[11, 21]),
            (20, NONE, &[11, 21]),
            (21, NONE, &[21]),
            (90, NONE, &[21]),
            (90, (21, 9), &[21]),
            (90, (20, 9), &[11, 21]),
            (90, (11, 9), &[11, 21]),
            (90, (10, 9), &[1, 11, 21]),
            (90, (10, 1), &[11, 21]),
            (90, (10, 0), &[21]),
            (11, (10, 1), &[1, 11, 21]),
        ] {
            for first in [1, 11, 21] {
                fs::write(segment_path(d.path(), 0, first), file_header(MAGIC, 0, first, &[7; 16], 1)).unwrap();
            }
            let gone = reclaim(d.path(), 0, &[7; 16], start, keep, false).unwrap();
            let want = (left.to_vec(), 3 - left.len() as u64);
            assert_eq!((segments(d.path(), 0).unwrap(), gone), want, "{start} {keep:?}");
        }
    }

    #[test]
    fn a_part_of_the_log_is_read_as_it_was_written() {
        let d = crate::testdir::TestDir::new("read-range");
        let (dir, uuid) = (d.path(), [7; 16]);
        fs::create_dir_all(stream_dir(dir, 0)).unwrap();
        let mut w = Writer::open(dir, 0, uuid, 1, (MAX_FLUSH + BLOCK) as u64, None).unwrap();
        w.begun = Some(Vec::new());
        const N: u64 = 300;
        const BIG: usize = 200_000;
        for lsn in 1..=N {
            let group = lsn % 7 == 3;
            let size = if lsn % 5 == 0 { BIG } else { (lsn * 37 % 300) as usize };
            let rest = if group { record_size(BIG) } else { 0 };
            w.append(RecType::Update, 256, ObjectId::new(1, lsn), lsn, 1, &vec![lsn as u8; size], rest);
            if !group && (lsn % 11 == 0 || lsn == N) {
                w.flush();
            }
        }
        let sent: Vec<u8> = w.begun.take().unwrap().iter().flat_map(|c| &c.frame[CHUNK_HEAD..]).copied().collect();
        let mut all = Vec::new();
        while all.last().is_none_or(|&(_, end): &(usize, usize)| end < sent.len()) {
            let at = all.last().map_or(0, |a| a.1);
            all.push((at, at + claimed(&sent[at..]).unwrap().0));
        }
        let segs = segments(dir, 0).unwrap();
        assert!(all.len() as u64 == N && segs.len() > 2, "{} {segs:?}", all.len());
        let read = |from, to| {
            let (mut got, mut next) = (Vec::new(), None);
            let whole = read_range(dir, 0, &uuid, from, to, |r, lsn, more| {
                assert!(next.is_none_or(|n| n == lsn) && more == (lsn % 7 == 3));
                next = Some(lsn + 1);
                if lsn >= from {
                    got.extend_from_slice(r);
                }
                true
            });
            (whole, got)
        };
        for from in (1..=N).step_by(13).chain(segs.iter().flat_map(|&s| [s.max(2) - 1, s])) {
            for to in [from, from + 1, (from + 100).min(N + 1), N + 1] {
                let want = if from == to { &[][..] } else { &sent[all[from as usize - 1].0..all[to as usize - 2].1] };
                assert!(read(from, to) == (true, want.to_vec()), "{from} {to}");
            }
        }
        assert!(!read(N, N + 2).0);
        let mut n = 0;
        assert!(
            !read_range(dir, 0, &uuid, 1, N, |_, _, _| {
                n += 1;
                n < 5
            }) && n == 5
        );
        fs::remove_file(segment_path(dir, 0, segs[1])).unwrap();
        assert!(!read(1, segs[2] + 1).0 && !read(segs[1], segs[2]).0 && read(segs[2], segs[2] + 1).0);
        fs::remove_file(segment_path(dir, 0, 1)).unwrap();
        assert!(!read(1, 2).0);
    }

    #[test]
    fn record_round_trips_and_every_single_bit_flip_is_rejected() {
        let payload: Vec<u8> = (0..37u8).collect();
        let mut buf = vec![0u8; record_size(payload.len())];
        let n = encode(&rec(&payload), &mut buf);
        assert_eq!(n, buf.len());
        assert_eq!(decode(&buf), Some((rec(&payload), n)));
        for bit in 0..n * 8 {
            let mut b = buf.clone();
            b[bit / 8] ^= 1 << (bit % 8);
            assert!(decode(&b).map(|(r, _)| r) != Some(rec(&payload)), "bit {bit}");
            assert!(decode(&b).is_none(), "bit {bit} accepted");
        }
    }

    #[test]
    fn header_layout_matches_the_cxx_struct() {
        let payload = [0xabu8; 3];
        let mut buf = vec![0u8; record_size(3)];
        encode(&rec(&payload), &mut buf);
        assert_eq!(buf.len(), 64);
        assert_eq!(u32_at(&buf, 4), 64);
        assert_eq!(le64(&buf[8..]), 7);
        assert_eq!(u16_at(&buf, 16), 2);
        assert_eq!(u32_at(&buf, 20), 256);
        assert_eq!(&buf[24..40], &ObjectId::new(1, 2).to_bytes());
        assert_eq!(le64(&buf[40..]), 3);
        assert_eq!(u16_at(&buf, 48), 1);
        assert_eq!(u32_at(&buf, 52), 3);
        assert_eq!(&buf[56..59], &payload);
        assert_eq!(&buf[59..], &[0; 5]);
    }

    #[test]
    fn truncated_records_are_rejected() {
        let payload = [1u8; 100];
        let mut buf = vec![0u8; record_size(100)];
        encode(&rec(&payload), &mut buf);
        for n in 0..buf.len() {
            assert!(decode(&buf[..n]).is_none(), "{n}");
        }
    }

    #[test]
    fn no_flush_splits_a_group() {
        let d = crate::testdir::TestDir::new("groups");
        std::fs::create_dir_all(stream_dir(d.path(), 0)).unwrap();
        let mut w = Writer::open(d.path(), 0, [1; 16], 1, 4 << 20, None).unwrap();
        let payload = vec![0; 300_000];
        for i in 0..40 {
            let rest = (3 - i % 4) * record_size(payload.len());
            w.append(RecType::Update, 256, ObjectId::new(1, 2), 1, 1, &payload, rest);
        }
        let last: Vec<_> = w.full.iter().chain([&w.active]).map(|b| b.last).collect();
        assert_eq!(last, (1..=10).map(|g| 4 * g).collect::<Vec<_>>());
    }

    #[test]
    #[should_panic(expected = "a flush inside an atomic group")]
    fn a_group_is_logged_whole_before_a_flush() {
        let d = crate::testdir::TestDir::new("open-group");
        std::fs::create_dir_all(stream_dir(d.path(), 0)).unwrap();
        let mut w = Writer::open(d.path(), 0, [1; 16], 1, 4 << 20, None).unwrap();
        w.append(RecType::Update, 256, ObjectId::new(1, 2), 1, 1, &[0; 8], 64);
        w.flush();
    }

    #[test]
    fn a_buffer_on_its_way_to_the_disk_counts() {
        let d = crate::testdir::TestDir::new("buffers");
        std::fs::create_dir_all(stream_dir(d.path(), 0)).unwrap();
        let mut w = Writer::open(d.path(), 0, [1; 16], 1, 4 << 20, None).unwrap();
        for _ in 0..3 {
            assert_eq!(w.stats().capacity, 2 * MAX_FLUSH);
            w.append(RecType::Update, 256, ObjectId::new(1, 2), 1, 1, &[0; 8], 0);
            w.start();
            assert_eq!(w.stats().capacity, 2 * MAX_FLUSH);
            w.finish();
        }
    }
}
