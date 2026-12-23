//! The persistent format boundary: WAL bytes, format 2 (spec section 12, C++ include/snc/wal_format.h),
//! the segment writer, and the stream scan. The open durability contract (D-02, D-06, R-23,
//! O-FLOOR) would change what lives here and nothing above it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::crc32c::crc32c;
use crate::id::{ObjectId, le64};
use crate::shard::OpenError;

pub const BLOCK: usize = 4096;
pub const FORMAT: u16 = 2;
const MAGIC: &[u8; 8] = b"SNCWAL01";
const FILE_HEADER: usize = 48;
pub const RECORD_HEADER: usize = 56;
const FRAME: usize = 72;
pub const MAX_PAYLOAD: usize = 1 << 20;
/// Most bytes one flush writes before its sync, its two frames included. Recovery uses it as the
/// torn-tail window (C4).
pub const MAX_FLUSH: usize = 2 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u16)]
pub enum RecType {
    Create = 1,
    Update = 2,
    Delete = 3,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Record<'a> {
    pub lsn: u64,
    pub rec_type: RecType,
    pub type_id: u32,
    pub id: ObjectId,
    pub version: u64,
    pub schema_ver: u16,
    pub payload: &'a [u8],
}

pub fn record_size(payload_len: usize) -> usize {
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
    out[18..20].fill(0);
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

/// A self-validating record (C3) at the front of `b`, and its size. Flags other than 0, such as
/// C++'s atomic groups, belong to features this slice does not have, so such a record is refused.
pub fn decode(b: &[u8]) -> Option<(Record<'_>, usize)> {
    if b.len() < RECORD_HEADER {
        return None;
    }
    let total = u32_at(b, 4) as usize;
    let payload_len = u32_at(b, 52) as usize;
    if total > b.len() || payload_len > MAX_PAYLOAD || record_size(payload_len) != total {
        return None;
    }
    let rec_type = match u16_at(b, 16) {
        1 => RecType::Create,
        2 => RecType::Update,
        3 => RecType::Delete,
        _ => return None,
    };
    if u16_at(b, 18) != 0 || crc32c(&b[4..total]) != u32_at(b, 0) {
        return None;
    }
    let r = Record {
        lsn: le64(&b[8..]),
        rec_type,
        type_id: u32_at(b, 20),
        id: ObjectId::from_bytes(&b[24..40]),
        version: le64(&b[40..]),
        schema_ver: u16_at(b, 48),
        payload: &b[RECORD_HEADER..RECORD_HEADER + payload_len],
    };
    Some((r, total))
}

fn file_header(first_lsn: u64, uuid: &[u8; 16], nonce: u64) -> [u8; FILE_HEADER] {
    let mut h = [0u8; FILE_HEADER];
    h[..8].copy_from_slice(MAGIC);
    h[8..10].copy_from_slice(&FORMAT.to_le_bytes());
    // stream 0 at [10..12]
    h[16..24].copy_from_slice(&nonce.to_le_bytes());
    h[24..32].copy_from_slice(&first_lsn.to_le_bytes());
    h[32..48].copy_from_slice(uuid);
    let crc = crc32c(&h);
    h[12..16].copy_from_slice(&crc.to_le_bytes());
    h
}

/// (first LSN, nonce) of a valid header.
fn header_ok(b: &[u8], uuid: &[u8; 16]) -> Option<(u64, u64)> {
    let mut h: [u8; FILE_HEADER] = b.get(..FILE_HEADER)?.try_into().ok()?;
    let crc = u32_at(&h, 12);
    h[12..16].fill(0);
    let ok =
        &h[..8] == MAGIC && u16_at(&h, 8) == FORMAT && u16_at(&h, 10) == 0 && &h[32..48] == uuid && crc32c(&h) == crc;
    ok.then(|| (le64(&h[24..]), le64(&h[16..])))
}

/// A header of another format, valid otherwise (R-32): its format.
fn other_format(b: &[u8]) -> Option<u16> {
    let mut h: [u8; FILE_HEADER] = b.get(..FILE_HEADER)?.try_into().ok()?;
    let crc = u32_at(&h, 12);
    h[12..16].fill(0);
    (&h[..8] == MAGIC && crc32c(&h) == crc && u16_at(&h, 8) != FORMAT).then(|| u16_at(&h, 8))
}

pub fn stream_dir(dir: &Path) -> PathBuf {
    dir.join("wal").join("s000")
}

fn segment_path(dir: &Path, first_lsn: u64) -> PathBuf {
    stream_dir(dir).join(format!("{first_lsn:016x}.wal"))
}

/// First LSNs of the stream's segments, ascending. Other files (C++'s spare.tmp) are not segments.
pub fn segments(dir: &Path) -> io::Result<Vec<u64>> {
    let mut v = Vec::new();
    for e in fs::read_dir(stream_dir(dir))? {
        let name = e?.file_name();
        let Some(hex) = name.to_str().and_then(|n| n.strip_suffix(".wal")) else { continue };
        if hex.len() == 16
            && let Ok(lsn) = u64::from_str_radix(hex, 16)
        {
            v.push(lsn);
        }
    }
    v.sort_unstable();
    Ok(v)
}

/// The K2 watermark (docs/AFR_001_D02_CRASH_DESIGN.md section 4): two 4 KiB slots alternating by
/// generation, each naming the stream's acknowledged end. Same layout as C++ WatermarkSlot: a slot
/// is eight copies of one 512-byte sector, so any one sector of a misdirected write identifies
/// itself (FM-6). The key is random per file and never leaves it, so payload bytes a client chose
/// cannot pass for a watermark sector.
const WM_MAGIC: &[u8; 8] = b"SNCWMRK1";
const WM_SECTOR: usize = 512;

fn watermark_path(dir: &Path) -> PathBuf {
    stream_dir(dir).join("watermark")
}

fn encode_watermark(slot: &mut [u8], uuid: &[u8; 16], key: &[u8; 16], generation: u64, lsn: u64) {
    let slot = &mut slot[..BLOCK];
    slot.fill(0);
    let s = &mut slot[..WM_SECTOR];
    s[..8].copy_from_slice(WM_MAGIC);
    s[8..10].copy_from_slice(&FORMAT.to_le_bytes());
    s[16..24].copy_from_slice(&generation.to_le_bytes());
    s[24..40].copy_from_slice(uuid);
    s[40..48].copy_from_slice(&lsn.to_le_bytes());
    s[48..64].copy_from_slice(key);
    let crc = crc32c(s);
    s[12..16].copy_from_slice(&crc.to_le_bytes());
    let (first, rest) = slot.split_at_mut(WM_SECTOR);
    rest.chunks_mut(WM_SECTOR).for_each(|c| c.copy_from_slice(first));
}

/// A valid sector of any stream or space.
struct WmSector {
    generation: u64,
    lsn: u64,
    space: [u8; 16],
    stream: u16,
    key: [u8; 16],
}

fn watermark_sector(b: &[u8]) -> Option<WmSector> {
    let b = b.get(..WM_SECTOR)?;
    if &b[..8] != WM_MAGIC || u16_at(b, 8) != FORMAT {
        return None;
    }
    let mut c = b.to_vec();
    c[12..16].fill(0);
    (crc32c(&c) == u32_at(b, 12)).then(|| WmSector {
        generation: le64(&b[16..]),
        lsn: le64(&b[40..]),
        space: b[24..40].try_into().unwrap(),
        stream: u16_at(b, 10),
        key: b[48..64].try_into().unwrap(),
    })
}

fn watermark_slot(b: &[u8]) -> Option<WmSector> {
    let b = b.get(..BLOCK)?;
    b.chunks(WM_SECTOR).all(|c| c == &b[..WM_SECTOR]).then(|| watermark_sector(b)).flatten()
}

pub enum Watermark {
    Missing,
    Damaged,
    /// (LSN, generation, key) of the newest valid slot.
    At(u64, u64, [u8; 16]),
}

pub fn read_watermark(dir: &Path, uuid: &[u8; 16]) -> io::Result<Watermark> {
    let b = match fs::read(watermark_path(dir)) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Watermark::Missing),
        Err(e) => return Err(e),
    };
    if b.len() != 2 * BLOCK {
        return Ok(Watermark::Damaged);
    }
    let best = b
        .chunks(BLOCK)
        .filter_map(watermark_slot)
        .filter(|w| &w.space == uuid && w.stream == 0)
        .max_by_key(|w| w.generation);
    Ok(best.map_or(Watermark::Damaged, |w| Watermark::At(w.lsn, w.generation, w.key)))
}

/// What recovery read may still be only in the page cache after a process crash: it becomes
/// durable here before it counts as acknowledged state. A failure stops the process (C7).
pub fn sync_segments(dir: &Path) {
    let all = segments(dir)
        .and_then(|segs| segs.iter().try_for_each(|&first| File::open(segment_path(dir, first))?.sync_all()));
    if let Err(e) = all {
        fatal("syncing recovered WAL segments", e);
    }
}

pub fn sync_dir(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

pub struct ScanEnd {
    /// The LSN the stream continues with.
    pub next_lsn: u64,
    pub torn_tails: u64,
}

/// Delivers the stream's records in LSN order. A segment ends at its first record that is invalid,
/// out of sequence, or a zero block (spec "End of log"). Anything valid more than one flush past
/// that end cannot be a torn tail and is refused as corruption (C4); a gap between segments too.
/// A read error is an I/O error, never an end of log.
pub fn scan(dir: &Path, uuid: &[u8; 16], mut f: impl FnMut(&Record)) -> Result<ScanEnd, OpenError> {
    let corrupt = |m: String| Err(OpenError::Corrupt(m));
    let segs = segments(dir).map_err(context("listing WAL segments"))?;
    let mut expected = 1;
    let mut torn_tails = 0;
    let wpath = watermark_path(dir);
    let wm = read_watermark(dir, uuid).map_err(context(&format!("reading {}", wpath.display())))?;
    for (i, &first) in segs.iter().enumerate() {
        let path = segment_path(dir, first);
        let buf = fs::read(&path).map_err(context(&format!("reading {}", path.display())))?;
        let Some((first_lsn, nonce)) = header_ok(&buf, uuid).filter(|&(l, _)| l == first && buf.len() >= BLOCK) else {
            if i + 1 == segs.len() && first == expected && buf.iter().all(|&b| b == 0) {
                break; // the newest segment's creation was cut short
            }
            if let Some(v) = other_format(&buf) {
                return corrupt(format!("{}: format {v}, this build reads only {FORMAT}", path.display()));
            }
            return corrupt(format!("{}: bad segment header", path.display()));
        };
        if first_lsn != expected {
            return corrupt(format!("{}: starts at LSN {first_lsn}, stream is at {expected}", path.display()));
        }
        let mut off = BLOCK;
        let end = loop {
            match decode(&buf[off..]) {
                Some((r, len)) if r.lsn == expected => {
                    f(&r);
                    expected += 1;
                    off += len;
                }
                _ if frame(&buf[off..]).is_some() => off += FRAME,
                _ => {
                    let block_end = (off / BLOCK + 1) * BLOCK;
                    let rest = &buf[off..block_end.min(buf.len())];
                    if !off.is_multiple_of(BLOCK) && rest.iter().all(|&b| b == 0) && block_end < buf.len() {
                        off = block_end; // padding after a flush
                    } else {
                        break off;
                    }
                }
            }
        };
        // AFR-D-02 5.2 step 1: one flush in flight, so a frame of this segment whose flush starts
        // above the end proves the missing records were acknowledged. The whole segment is
        // searched: the walk can step over such a frame before it stops.
        let lost = (BLOCK..buf.len().saturating_sub(FRAME - 1)).step_by(8).find_map(|at| {
            frame(&buf[at..])
                .filter(|f| f.nonce == nonce && f.last >= f.first && f.first > expected)
                .map(|f| (at, f.first))
        });
        if let Some((at, f)) = lost {
            return corrupt(format!(
                "{}: acknowledged WAL records missing from LSN {expected} (frame for LSN {f} at offset {at})",
                path.display()
            ));
        }
        // FM-6: a watermark write for LSN W >= the end that landed here instead of its file leaves
        // the file behind the acknowledged end; any one sector of it past the walk, under the
        // file's key, is the trace. Sectors inside valid records are payload.
        let misdirected = match &wm {
            Watermark::At(_, _, key) => (end / WM_SECTOR * WM_SECTOR..buf.len()).step_by(WM_SECTOR).find(|&at| {
                watermark_sector(&buf[at..])
                    .is_some_and(|w| &w.space == uuid && w.stream == 0 && &w.key == key && w.lsn >= expected)
            }),
            _ => None,
        };
        if let Some(at) = misdirected {
            return corrupt(format!("{}: a WAL watermark sector inside a WAL segment at offset {at}", path.display()));
        }
        if let Some(at) = valid_record_after(&buf, end + MAX_FLUSH) {
            return corrupt(format!(
                "{}: valid record at offset {at} after the log ended at {end} (LSN {expected})",
                path.display()
            ));
        }
        if buf[end..].iter().any(|&b| b != 0) {
            torn_tails += 1;
        }
    }
    match wm {
        Watermark::Missing if !segs.is_empty() => {
            return corrupt(format!("{}: WAL watermark missing", wpath.display()));
        }
        Watermark::Damaged if !segs.is_empty() => {
            return corrupt(format!("{}: damaged WAL watermark", wpath.display()));
        }
        Watermark::At(w, ..) if w >= expected => {
            return corrupt(format!(
                "{}: acknowledged WAL records missing from LSN {expected} (watermark {w})",
                stream_dir(dir).display()
            ));
        }
        _ => {}
    }
    Ok(ScanEnd { next_lsn: expected, torn_tails })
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

fn valid_record_after(buf: &[u8], from: usize) -> Option<usize> {
    let from = (from + 7) & !7;
    if buf.get(from..).is_none_or(|rest| rest.iter().all(|&b| b == 0)) {
        return None;
    }
    (from..buf.len()).step_by(8).find(|&at| decode(&buf[at..]).is_some())
}

/// Some filesystems (tmpfs) refuse O_DIRECT; the writer then falls back to buffered writes,
/// which the durability contract places outside every guarantee, and says so through `direct()`.
#[cfg(target_arch = "x86_64")]
const O_DIRECT: i32 = 0o40000;
#[cfg(target_arch = "aarch64")]
const O_DIRECT: i32 = 0o200000;

/// One stream's appender. Records are buffered; `flush` writes them block-padded at a block
/// boundary and syncs before advancing `durable_lsn`, so durability is a prefix (C2).
pub struct Writer {
    dir: PathBuf,
    uuid: [u8; 16],
    segment_bytes: u64,
    file: File,
    direct: bool,
    seg_off: u64,
    nonce: u64,
    raw: Vec<u8>,
    start: usize,
    len: usize,
    first_lsn: u64,
    next_lsn: u64,
    durable_lsn: u64,
    wm: File,
    wm_gen: u64,
    wm_key: [u8; 16],
}

impl Writer {
    /// Starts a new segment at `next_lsn`. `segment_bytes` must leave room for one flush.
    pub fn open(dir: &Path, uuid: [u8; 16], next_lsn: u64, segment_bytes: u64) -> io::Result<Writer> {
        assert!(segment_bytes >= (MAX_FLUSH + BLOCK) as u64 && segment_bytes.is_multiple_of(BLOCK as u64));
        let raw = vec![0u8; MAX_FLUSH + 2 * BLOCK];
        let start = raw.as_ptr().align_offset(BLOCK);
        assert!(start < BLOCK);
        let end = next_lsn - 1;
        let (wm_gen, w, wm_key) = match read_watermark(dir, &uuid)? {
            Watermark::At(w, ..) if w > end => return Err(io::Error::other(format!("WAL watermark {w} above {end}"))),
            Watermark::At(w, g, k) => (g, w, k),
            // Without a segment nothing is acknowledged, and a crash inside the file's creation
            // leaves it damaged: it is made again.
            _ if !segments(dir)?.is_empty() => return Err(io::Error::other("WAL watermark missing or damaged")),
            _ => {
                let key = crate::space::random_uuid()?;
                let mut b = vec![0u8; 2 * BLOCK];
                encode_watermark(&mut b, &uuid, &key, 2, end);
                encode_watermark(&mut b[BLOCK..], &uuid, &key, 1, end);
                let f = OpenOptions::new().write(true).create(true).truncate(true).open(watermark_path(dir))?;
                f.write_all_at(&b, 0)?;
                f.sync_all()?;
                sync_dir(&stream_dir(dir))?;
                (2, end, key)
            }
        };
        let (file, direct, nonce) = new_segment(dir, &uuid, next_lsn, segment_bytes)?;
        let mut writer = Writer {
            dir: dir.to_owned(),
            uuid,
            segment_bytes,
            file,
            direct,
            seg_off: BLOCK as u64,
            nonce,
            raw,
            start,
            len: 0,
            first_lsn: next_lsn,
            next_lsn,
            durable_lsn: end,
            wm: OpenOptions::new().write(true).open(watermark_path(dir))?,
            wm_gen,
            wm_key,
        };
        if w != end {
            writer.write_watermark(end)?;
        }
        Ok(writer)
    }

    fn write_watermark(&mut self, lsn: u64) -> io::Result<()> {
        self.put_watermark(lsn)?;
        self.wm.sync_data()?;
        self.wm_gen += 1;
        Ok(())
    }

    fn put_watermark(&self, lsn: u64) -> io::Result<()> {
        let mut slot = vec![0u8; BLOCK];
        encode_watermark(&mut slot, &self.uuid, &self.wm_key, self.wm_gen + 1, lsn);
        self.wm.write_all_at(&slot, ((self.wm_gen + 1) % 2) * BLOCK as u64)
    }

    pub fn durable_lsn(&self) -> u64 {
        self.durable_lsn
    }

    pub fn direct(&self) -> bool {
        self.direct
    }

    /// Buffers a record with the next LSN and returns it. Flushes first when it would not fit.
    pub fn append(
        &mut self,
        rec_type: RecType,
        type_id: u32,
        id: ObjectId,
        version: u64,
        schema_ver: u16,
        payload: &[u8],
    ) -> u64 {
        let size = record_size(payload.len());
        assert!(size <= MAX_FLUSH - 2 * FRAME);
        if self.len + size > MAX_FLUSH - 2 * FRAME {
            self.flush();
        }
        if self.len == 0 {
            self.first_lsn = self.next_lsn;
        }
        let lsn = self.next_lsn;
        let r = Record { lsn, rec_type, type_id, id, version, schema_ver, payload };
        let at = self.start + FRAME + self.len;
        self.len += encode(&r, &mut self.raw[at..]);
        self.next_lsn += 1;
        lsn
    }

    /// Group commit: makes every buffered record durable. Any write or sync error stops the
    /// process (C7): after a failed sync the state of the page cache is unknowable.
    pub fn flush(&mut self) {
        if self.len == 0 {
            return;
        }
        let used = FRAME + self.len + FRAME;
        let padded = used.div_ceil(BLOCK) * BLOCK;
        if self.seg_off + padded as u64 > self.segment_bytes {
            match new_segment(&self.dir, &self.uuid, self.first_lsn, self.segment_bytes) {
                Ok((file, direct, nonce)) => {
                    (self.file, self.direct, self.seg_off, self.nonce) = (file, direct, BLOCK as u64, nonce)
                }
                Err(e) => fatal("WAL segment rollover", e),
            }
        }
        let f = Frame { first: self.first_lsn, last: self.next_lsn - 1, nonce: self.nonce };
        let buf = &mut self.raw[self.start..self.start + padded];
        encode_frame(&f, buf);
        encode_frame(&f, &mut buf[FRAME + self.len..]);
        buf[used..].fill(0);
        if let Err(e) = self.file.write_all_at(buf, self.seg_off) {
            fatal("WAL write", e);
        }
        if let Err(e) = self.file.sync_data() {
            fatal("WAL sync", e);
        }
        self.seg_off += padded as u64;
        self.len = 0;
        if let Err(e) = self.put_watermark(self.next_lsn - 1) {
            fatal("WAL watermark write", e);
        }
        if let Err(e) = self.wm.sync_data() {
            fatal("WAL watermark sync", e);
        }
        self.wm_gen += 1;
        self.durable_lsn = self.next_lsn - 1;
    }
}

/// Creates a segment: sized, header written and synced, directory synced (C8), before any
/// record goes in. A leftover segment of the same name holds no valid record (the scan ended
/// at its start), so it is replaced.
fn new_segment(dir: &Path, uuid: &[u8; 16], first_lsn: u64, bytes: u64) -> io::Result<(File, bool, u64)> {
    let path = segment_path(dir, first_lsn);
    let sdir = stream_dir(dir);
    if path.exists() {
        fault("leftover-remove").and_then(|_| fs::remove_file(&path)).map_err(context("leftover segment removal"))?;
        fault("leftover-sync").and_then(|_| sync_dir(&sdir)).map_err(context("leftover segment directory sync"))?;
    }
    let open = |flags| OpenOptions::new().read(true).write(true).create_new(true).custom_flags(flags).open(&path);
    let (file, direct) = match open(O_DIRECT) {
        Ok(f) => (f, true),
        Err(e) if e.kind() == ErrorKind::InvalidInput => (open(0)?, false),
        Err(e) => return Err(e),
    };
    fault("set-len").and_then(|_| file.set_len(bytes)).map_err(context("segment sizing"))?;
    let mut block = vec![0u8; 2 * BLOCK];
    let at = block.as_ptr().align_offset(BLOCK);
    let nonce = new_nonce()?;
    block[at..at + FILE_HEADER].copy_from_slice(&file_header(first_lsn, uuid, nonce));
    fault("header-write")
        .and_then(|_| file.write_all_at(&block[at..at + BLOCK], 0))
        .map_err(context("segment header write"))?;
    fault("header-sync").and_then(|_| file.sync_all()).map_err(context("segment header sync"))?;
    fault("dir-sync").and_then(|_| sync_dir(&sdir)).map_err(context("segment directory sync"))?;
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

fn context(what: &str) -> impl FnOnce(io::Error) -> io::Error + '_ {
    move |e| io::Error::new(e.kind(), format!("{what}: {e}"))
}

/// Test builds only (`--features faults`): SNC_FAULT=POINT:N fails the N-th pass through POINT with EIO.
#[cfg(feature = "faults")]
fn fault(point: &str) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static PASSES: AtomicU64 = AtomicU64::new(0);
    let spec = std::env::var("SNC_FAULT").unwrap_or_default();
    let Some((p, n)) = spec.split_once(':').filter(|(p, _)| *p == point) else { return Ok(()) };
    if PASSES.fetch_add(1, Ordering::Relaxed) + 1 != n.parse::<u64>().unwrap_or(0) {
        return Ok(());
    }
    eprintln!("snc: fault injected: {p} pass {n}");
    Err(io::Error::from_raw_os_error(5))
}

#[cfg(not(feature = "faults"))]
fn fault(_: &str) -> io::Result<()> {
    Ok(())
}

pub fn fatal(what: &str, e: io::Error) -> ! {
    eprintln!("snc: {what} failed: {e}; stopping (spec C7)");
    std::process::abort()
}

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
            payload,
        }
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
}
