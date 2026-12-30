//! The superblock (spec section 12; docs/AFR_001_D02_CRASH_DESIGN.md section 2): superblock.a and
//! superblock.b each hold two 8 KiB slots, at offsets 0 and SPACING. Generation g goes to slot
//! g mod 2 of both files, so the slots holding g - 1 are never overwritten (C6); the spacing
//! exceeds any single write, so one misdirected write touches at most one slot.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::FileExt;
use std::path::Path;

use crate::crc32c::crc32c;
use crate::id::le64;
use crate::lease::Block;
use crate::sys::{self, Extent};
use crate::wal::{BLOCK, FORMAT, MAX_FLUSH, strerror, sync_dir};

const MAGIC: &[u8; 8] = b"SNCSUPR1";
const SLOT: usize = 8192;
/// One slot plus the Linux default ceiling on one device command (4 MiB), as in C++.
const SPACING: u64 = SLOT as u64 + (4 << 20);
const FILE_BYTES: u64 = 2 * SPACING;
const FILES: [&str; 2] = ["superblock.a", "superblock.b"];
const FIELDS_END: usize = 88;
/// The data directory keeps `role`.
const ROLE_TRACKED: u16 = 1;
const _: () = assert!(SPACING >= (SLOT + MAX_FLUSH) as u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Superblock {
    pub flags: u16,
    pub generation: u64,
    pub uuid: [u8; 16],
    pub next_lease: u64,
    pub active_ckpt: u64,
    pub term: u64,
    /// The last lease block, [lease_lo, lease_hi), and who gave it.
    pub lease_lo: u64,
    pub lease_hi: u64,
    pub lease_authority: u64,
}

impl Superblock {
    /// Every directory that this build writes has its role on record.
    pub fn track_role(&mut self) {
        self.flags |= ROLE_TRACKED;
    }

    pub fn tracks_role(&self) -> bool {
        self.flags & ROLE_TRACKED != 0
    }

    pub(crate) fn new(uuid: [u8; 16]) -> Superblock {
        Superblock {
            flags: ROLE_TRACKED,
            generation: 0,
            uuid,
            next_lease: 1,
            active_ckpt: 0,
            term: 0,
            lease_lo: 0,
            lease_hi: 0,
            lease_authority: 0,
        }
    }

    pub(crate) fn hold(&mut self, b: Block, shards: u16) {
        (self.lease_lo, self.lease_hi, self.lease_authority) = (b.lo, b.hi, b.authority);
        self.next_lease = b.lo + u64::from(shards);
    }

    fn encode(&self) -> Vec<u8> {
        let mut b = vec![0u8; SLOT];
        b[..8].copy_from_slice(MAGIC);
        b[8..10].copy_from_slice(&FORMAT.to_le_bytes());
        b[10..12].copy_from_slice(&self.flags.to_le_bytes());
        b[16..24].copy_from_slice(&self.generation.to_le_bytes());
        b[24..40].copy_from_slice(&self.uuid);
        b[40..48].copy_from_slice(&self.next_lease.to_le_bytes());
        b[48..56].copy_from_slice(&self.active_ckpt.to_le_bytes());
        b[56..64].copy_from_slice(&self.term.to_le_bytes());
        b[64..72].copy_from_slice(&self.lease_lo.to_le_bytes());
        b[72..80].copy_from_slice(&self.lease_hi.to_le_bytes());
        b[80..88].copy_from_slice(&self.lease_authority.to_le_bytes());
        let crc = crc32c(&b);
        b[12..16].copy_from_slice(&crc.to_le_bytes());
        b
    }

    /// A valid copy, or nothing; a valid copy of another format is an error (R-32).
    fn decode(b: &[u8], path: &Path) -> Result<Option<Superblock>, String> {
        if b.len() < FIELDS_END || &b[..8] != MAGIC {
            return Ok(None);
        }
        let mut c = b.to_vec();
        c[12..16].fill(0);
        if crc32c(&c) != u32::from_le_bytes(b[12..16].try_into().unwrap()) {
            return Ok(None);
        }
        let v = u16::from_le_bytes(b[8..10].try_into().unwrap());
        if v != FORMAT {
            return Err(format!(
                "superblock copy {} has format {v}; this build reads only format {FORMAT}",
                path.display()
            ));
        }
        Ok(Some(Superblock {
            flags: u16::from_le_bytes(b[10..12].try_into().unwrap()),
            generation: le64(&b[16..]),
            uuid: b[24..40].try_into().unwrap(),
            next_lease: le64(&b[40..]),
            active_ckpt: le64(&b[48..]),
            term: le64(&b[56..]),
            lease_lo: le64(&b[64..]),
            lease_hi: le64(&b[72..]),
            lease_authority: le64(&b[80..]),
        }))
    }
}

/// Every valid copy, [file][slot], with its bytes.
type Slots = [[Option<(Superblock, Vec<u8>)>; 2]; 2];

fn read_slots(dir: &Path) -> Result<(Slots, Option<&'static str>), String> {
    let mut slots: Slots = Default::default();
    let mut bad = None;
    for (f, name) in FILES.iter().enumerate() {
        let path = dir.join(name);
        let shown = path.display();
        let unread = |e: io::Error| format!("cannot read superblock copy {shown}: {}", strerror(&e));
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                bad = Some(*name);
                continue;
            }
            Err(e) => return Err(unread(e)),
        };
        let len = file.metadata().map_err(unread)?.len();
        let read = |at: u64, n: usize| {
            let mut b = vec![0u8; n];
            file.read_exact_at(&mut b, at).map(|_| b).map_err(unread)
        };
        if len == BLOCK as u64 && Superblock::decode(&read(0, BLOCK)?, &path)?.is_some() {
            return Err(format!(
                "superblock copy {shown} has the one-copy layout of a format-2 build before the four-slot \
                 superblock; this build reads only the four-slot layout"
            ));
        }
        if len != FILE_BYTES {
            bad = Some(*name);
        }
        for (k, at) in [0, SPACING].into_iter().enumerate() {
            if at + SLOT as u64 > len {
                break;
            }
            let b = read(at, SLOT)?;
            slots[f][k] = Superblock::decode(&b, &path)?.map(|sb| (sb, b));
        }
    }
    Ok((slots, bad))
}

/// The newest valid copy. Refuses two copies of one generation that differ, a copy of another
/// format (R-32), and, once any copy is valid, a missing file or one of the wrong size.
pub fn read(dir: &Path) -> Result<Option<Superblock>, String> {
    let (slots, bad) = read_slots(dir)?;
    let copies: Vec<_> = slots.iter().flatten().flatten().collect();
    for a in &copies {
        if copies.iter().any(|b| a.0.generation == b.0.generation && a.1 != b.1) {
            return Err(format!(
                "two superblock copies in {} hold generation {} with different contents",
                dir.display(),
                a.0.generation
            ));
        }
    }
    let best = copies.iter().map(|c| c.0).max_by_key(|s| s.generation);
    match (best, bad) {
        (Some(_), Some(name)) => {
            Err(format!("superblock file {} is missing or has the wrong size", dir.join(name).display()))
        }
        _ => Ok(best),
    }
}

/// Whether no lease can have been recorded and lost again, asked of a space without one before anything is repaired
/// (rule N, docs/RUST_STAGE2_DESIGN.md). The second file is written last and every later generation waits for it: slot 0
/// takes generation 2, and slot 1, which holds generation 1, then takes 3, the first with a lease. `second`: generation
/// 2 is the newest there is.
pub fn never_leased(dir: &Path, second: bool) -> Result<bool, String> {
    if second {
        let (slots, _) = read_slots(dir)?;
        return Ok(slots[1][1].as_ref().is_some_and(|c| c.0.generation == 1));
    }
    let path = dir.join(FILES[1]);
    let mut slot = vec![0u8; SLOT];
    let read = File::open(&path).and_then(|f| f.read_exact_at(&mut slot, 0));
    read.map_err(|e| format!("cannot read superblock copy {}: {}", path.display(), strerror(&e)))?;
    Ok(slot.iter().all(|&b| b == 0))
}

/// State of another engine or a later build that this one would ignore, and so must not serve over: its files
/// beside the WAL, or superblock fields past the ones `Superblock` reads.
pub fn foreign_state(dir: &Path) -> Result<Option<String>, String> {
    for n in ["links_generation", "node", "placement"] {
        match fs::symlink_metadata(dir.join(n)) {
            Ok(_) => return Ok(Some(n.into())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot check {n}: {e}")),
        }
    }
    let (slots, _) = read_slots(dir)?;
    let newest = slots.iter().flatten().flatten().max_by_key(|c| c.0.generation);
    let unread = newest.is_some_and(|(s, b)| s.flags & !ROLE_TRACKED != 0 || b[FIELDS_END..].iter().any(|&x| x != 0));
    Ok(unread.then(|| "superblock fields".into()))
}

/// Init: creates both files at full size and allocated, each synced, then the directory.
/// `init_with` checks their placement before any copy is written.
/// The files are created new; on an error, the ones this call created are removed.
pub fn create_files(dir: &Path) -> io::Result<()> {
    let undo = |made: usize, e: io::Error| {
        FILES[..made].iter().for_each(|n| drop(fs::remove_file(dir.join(n))));
        let _ = sync_dir(dir); // before the caller removes the stream, as in `remove_files`
        Err(e)
    };
    for (i, n) in FILES.iter().enumerate() {
        let f = match OpenOptions::new().write(true).create_new(true).open(dir.join(n)) {
            Ok(f) => f,
            Err(e) => return undo(i, e),
        };
        let sized = f.set_len(FILE_BYTES).and_then(|_| match sys::allocate(&f, FILE_BYTES) {
            Err(e) if e.raw_os_error() != Some(EOPNOTSUPP) => Err(e),
            _ => f.sync_all(),
        });
        if let Err(e) = sized {
            return undo(i + 1, e);
        }
    }
    sync_dir(dir).or_else(|e| undo(FILES.len(), e))
}

/// Removes both superblock files, for an init that made them and wrote no copy. Durable before its stream goes too:
/// such a file without the stream is not init's.
pub fn remove_files(dir: &Path) -> io::Result<()> {
    for n in FILES {
        let _ = fs::remove_file(dir.join(n));
    }
    sync_dir(dir)
}

const EOPNOTSUPP: i32 = 95;
const ENOTTY: i32 = 25;
const TMPFS: u64 = 0x0102_1994;
const EXT4: u64 = 0xEF53;
const XFS: u64 = 0x5846_5342;
/// FIEMAP extent flags a slot may not lie in: unknown, delalloc, encoded, not aligned, inline, shared.
const REFUSED: u32 = 0x2 | 0x4 | 0x8 | 0x100 | 0x200 | SHARED;
const SHARED: u32 = 0x2000;

/// Device placement of the four slots (docs/AFR_D02_SB_PLACEMENT_DESIGN.md).
#[derive(Debug, PartialEq, Eq)]
pub enum Placement {
    /// Device byte offsets, [file][slot].
    Pass([[u64; 2]; 2]),
    NoDevice,
    Unchecked(String),
    Fail(String),
}

/// Each slot one contiguous device range, and the two copies of each generation (files a and b
/// at the same offset) at least SPACING apart.
pub fn judge(files: &[Vec<Extent>; 2]) -> Placement {
    let mut at = [[0u64; 2]; 2];
    for (f, ext) in files.iter().enumerate() {
        for (k, dev_at) in at[f].iter_mut().enumerate() {
            let (lo, hi) = (k as u64 * SPACING, k as u64 * SPACING + SLOT as u64);
            let slot = format!("{} slot {k}", FILES[f]);
            let (mut pos, mut next) = (lo, 0);
            while pos < hi {
                let Some(e) = ext.iter().rev().find(|e| e.logical <= pos && pos < e.logical + e.length) else {
                    return Placement::Fail(format!("{slot} has no device blocks at offset {pos}"));
                };
                if e.flags & SHARED != 0 {
                    return Placement::Fail(format!(
                        "{slot} shares its blocks with another file (a reflink copy; plain cp makes one on XFS since \
                         coreutils 9); remove that copy, or copy with cp --reflink=never"
                    ));
                }
                if e.flags & REFUSED != 0 {
                    return Placement::Fail(format!("{slot} lies in an extent flagged {:#x}", e.flags));
                }
                let dev = e.physical + (pos - e.logical);
                if pos == lo {
                    *dev_at = dev;
                } else if dev != next {
                    return Placement::Fail(format!("{slot} is split on the device"));
                }
                let end = hi.min(e.logical + e.length);
                next = dev + (end - pos);
                pos = end;
            }
        }
    }
    for (k, (a, b)) in at[0].iter().zip(at[1]).enumerate() {
        let gap = a.abs_diff(b);
        if gap < SPACING {
            return Placement::Fail(format!(
                "the two copies in slot {k} are {gap} bytes apart on the device, below {SPACING}"
            ));
        }
    }
    Placement::Pass(at)
}

pub fn check_placement(dir: &Path) -> io::Result<Placement> {
    #[cfg(feature = "faults")]
    if let Some(p) = forced_placement() {
        return Ok(p);
    }
    match sys::fs_type(dir)? {
        TMPFS => return Ok(Placement::NoDevice),
        EXT4 | XFS => {}
        t => return Ok(Placement::Unchecked(format!("file system type {t:#x} is neither ext4 nor XFS"))),
    }
    let mut files: [Vec<Extent>; 2] = Default::default();
    for (f, n) in FILES.iter().enumerate() {
        match sys::extents(&File::open(dir.join(n))?, FILE_BYTES) {
            Ok(e) => files[f] = e,
            Err(e) if matches!(e.raw_os_error(), Some(EOPNOTSUPP | ENOTTY)) => {
                return Ok(Placement::Unchecked("the file system has no extent map".into()));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(judge(&files))
}

/// Test builds only: runs inside every placement check, before the result is forced.
#[cfg(feature = "faults")]
pub static PLACEMENT_HOOK: std::sync::Mutex<Option<fn()>> = std::sync::Mutex::new(None);

/// Test builds only (`--features faults`): SNC_SB_PLACEMENT=fail|unchecked forces the result.
#[cfg(feature = "faults")]
fn forced_placement() -> Option<Placement> {
    if let Some(hook) = *PLACEMENT_HOOK.lock().unwrap() {
        hook();
    }
    match std::env::var("SNC_SB_PLACEMENT").ok()?.as_str() {
        "fail" => Some(Placement::Fail("forced by SNC_SB_PLACEMENT".into())),
        "unchecked" => Some(Placement::Unchecked("forced by SNC_SB_PLACEMENT".into())),
        _ => None,
    }
}

/// Prints the result; refuses FAIL, and UNCHECKED unless allowed. An I/O error reading the
/// extent map is a refusal too.
pub fn require_placement(dir: &Path, allow_unchecked: bool) -> Result<(), String> {
    let d = dir.display();
    match check_placement(dir).map_err(|e| format!("cannot read the superblock placement in {d}: {e}"))? {
        Placement::Pass(at) => {
            eprintln!(
                "snc: superblock placement PASS: slot 0 at {} and {}, slot 1 at {} and {}",
                at[0][0], at[1][0], at[0][1], at[1][1]
            );
            Ok(())
        }
        Placement::NoDevice => {
            eprintln!("snc: superblock placement: {d} is on tmpfs; no device-placement evidence");
            Ok(())
        }
        Placement::Unchecked(why) if allow_unchecked => {
            eprintln!("snc: superblock placement UNCHECKED ({why}), accepted by --sb-placement unchecked");
            Ok(())
        }
        Placement::Unchecked(why) => Err(format!(
            "superblock placement in {d} cannot be checked ({why}); --sb-placement unchecked accepts that, \
             never in a qualified run"
        )),
        Placement::Fail(why) => Err(format!(
            "superblock placement check failed in {d}: {why}. This node does not start until the space is \
             re-seeded or re-initialized (docs/AFR_D02_SB_PLACEMENT_DESIGN.md)"
        )),
    }
}

/// Writes `sb` with the next generation into slot generation mod 2 of both files, each synced.
/// A missing file or one of the wrong size is damage, as on read.
pub fn write(dir: &Path, sb: &mut Superblock) -> io::Result<()> {
    if let Some(n) = FILES.iter().find(|n| fs::metadata(dir.join(n)).map(|m| m.len() != FILE_BYTES).unwrap_or(true)) {
        return Err(io::Error::other(format!("superblock file {n} is missing or has the wrong size")));
    }
    sb.generation += 1;
    write_slot(dir, &sb.encode(), sb.generation, [true, true])
}

fn write_slot(dir: &Path, bytes: &[u8], generation: u64, files: [bool; 2]) -> io::Result<()> {
    for (n, _) in FILES.iter().zip(files).filter(|(_, w)| *w) {
        let f = OpenOptions::new().write(true).open(dir.join(n))?;
        crate::wal::fault("sb-write")?;
        f.write_all_at(bytes, (generation % 2) * SPACING)?;
        f.sync_data()?;
    }
    Ok(())
}

/// Recovery, before the first write (design rule 4): the newest generation gets its copy in slot
/// g mod 2 of each file that lacks it, so it has two.
pub fn restore(dir: &Path) -> io::Result<()> {
    let (slots, _) = read_slots(dir).map_err(io::Error::other)?;
    let Some((sb, bytes)) = slots.iter().flatten().flatten().max_by_key(|c| c.0.generation).cloned() else {
        return Ok(());
    };
    let k = (sb.generation % 2) as usize;
    let lacks = [0, 1].map(|f| !matches!(&slots[f][k], Some((s, _)) if s.generation == sb.generation));
    write_slot(dir, &bytes, sb.generation, lacks)
}

/// Whether the newest generation is in both files.
pub fn both_copies(dir: &Path) -> io::Result<bool> {
    let (slots, bad) = read_slots(dir).map_err(io::Error::other)?;
    let newest = |f: &[Option<(Superblock, Vec<u8>)>; 2]| f.iter().flatten().map(|c| c.0.generation).max();
    Ok(bad.is_none() && newest(&slots[0]) == newest(&slots[1]))
}

pub fn random_uuid() -> io::Result<[u8; 16]> {
    let mut u = [0u8; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut u)?;
    Ok(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space() -> (crate::testdir::TestDir, Superblock) {
        let dir = crate::testdir::TestDir::new("sb");
        fs::create_dir_all(dir.path()).unwrap();
        let mut sb = Superblock::new([7; 16]);
        create_files(dir.path()).unwrap();
        write(dir.path(), &mut sb).unwrap();
        sb.next_lease = 2;
        write(dir.path(), &mut sb).unwrap();
        (dir, sb)
    }

    fn flip(dir: &Path, file: usize, slot: u64) {
        let p = dir.join(FILES[file]);
        let mut b = fs::read(&p).unwrap();
        b[(slot * SPACING) as usize + 41] ^= 1;
        fs::write(&p, b).unwrap();
    }

    fn whole(dev: u64, flags: u32) -> Vec<Extent> {
        vec![Extent { logical: 0, physical: dev, length: FILE_BYTES, flags: flags | 1 }]
    }

    fn ext(logical: u64, physical: u64, length: u64) -> Extent {
        Extent { logical, physical, length, flags: 0 }
    }

    fn passes(a: Vec<Extent>, b: Vec<Extent>) -> bool {
        matches!(judge(&[a, b]), Placement::Pass(_))
    }

    #[test]
    fn placement_is_judged_per_generation_pair() {
        let (m, base, s) = (SPACING, 1u64 << 30, SLOT as u64);
        assert!(passes(whole(base, 0), whole(base + 2 * m, 0)));
        assert!(passes(whole(base, 0), whole(base + m, 0)));
        assert!(!passes(whole(base, 0), whole(base + m - 1, 0)));
        assert!(!passes(whole(base + m - 1, 0), whole(base, 0)));
        // The R640 shape: a slot 1 and b slot 0 close, each generation's pair 8 MiB apart.
        let b8 = base + (8 << 20);
        assert!(passes(vec![ext(0, base, s), ext(m, base + m, s)], vec![ext(0, b8, s), ext(m, b8 + m, s)]));
        assert!(!passes(
            vec![ext(0, base, s), ext(m, base + m, s)],
            vec![ext(0, base + 4 * m, s), ext(m, base + m + s, s)]
        ));
        // A slot over two extents: fine when they meet on the device, refused when split.
        let h = s / 2;
        assert!(passes(vec![ext(0, base, h), ext(h, base + h, FILE_BYTES - h)], whole(base + 4 * m, 0)));
        assert!(!passes(
            vec![ext(0, base, h), ext(h, base + s + BLOCK as u64, FILE_BYTES - h)],
            whole(base + 4 * m, 0)
        ));
        // Unmapped slots (a sparse file) never pass.
        assert!(!passes(vec![ext(0, base, s)], whole(base + 4 * m, 0)));
        assert!(!passes(vec![ext(0, base, s - 1), ext(m, base + m, s)], whole(base + 4 * m, 0)));
        // Unwritten (fallocated) extents count; the refused flags do not.
        assert!(passes(whole(base, 0x800), whole(base + 2 * m, 0x800)));
        for flag in [0x2, 0x4, 0x8, 0x100, 0x200, 0x2000] {
            assert!(!passes(whole(base, 0), whole(base + 2 * m, flag)), "{flag:#x}");
        }
    }

    #[test]
    fn init_allocates_and_the_first_writes_move_no_slot() {
        // SNC_PLACEMENT_DIR names a directory on ext4 or XFS where the check must pass.
        let on = std::env::var_os("SNC_PLACEMENT_DIR");
        let dir = match &on {
            Some(d) => crate::testdir::TestDir::at(Path::new(d).join("sb-place")),
            None => crate::testdir::TestDir::new("sb-place"),
        };
        fs::create_dir_all(dir.path()).unwrap();
        create_files(dir.path()).unwrap();
        match check_placement(dir.path()).unwrap() {
            Placement::Pass(before) => {
                let mut sb = Superblock::new([7; 16]);
                write(dir.path(), &mut sb).unwrap();
                write(dir.path(), &mut sb).unwrap();
                assert_eq!(check_placement(dir.path()).unwrap(), Placement::Pass(before));
            }
            other => {
                assert!(on.is_none(), "{other:?}");
                eprintln!("placement here: {other:?} (no ext4 or XFS)");
            }
        }
    }

    #[test]
    fn create_files_removes_only_what_it_made() {
        let dir = crate::testdir::TestDir::new("sb-own");
        fs::create_dir_all(dir.path()).unwrap();
        fs::write(dir.path().join(FILES[1]), b"theirs").unwrap();
        assert_eq!(create_files(dir.path()).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert!(!dir.path().join(FILES[0]).exists());
        assert_eq!(fs::read(dir.path().join(FILES[1])).unwrap(), b"theirs");
    }

    #[test]
    fn init_fills_all_four_slots() {
        let dir = crate::testdir::TestDir::new("sb-init");
        crate::init(dir.path(), &crate::testdir::leases()).unwrap();
        let (slots, bad) = read_slots(dir.path()).unwrap();
        assert_eq!(bad, None);
        let gens: Vec<_> = slots.iter().flatten().map(|s| s.as_ref().map(|c| c.0.generation)).collect();
        assert_eq!(gens, [Some(2), Some(3), Some(2), Some(3)]);
    }

    #[test]
    fn a_generation_is_lost_only_with_both_copies() {
        let (dir, sb) = space();
        assert_eq!(read(dir.path()), Ok(Some(sb)));
        flip(dir.path(), 0, sb.generation % 2);
        assert_eq!(read(dir.path()), Ok(Some(sb)));
        flip(dir.path(), 1, sb.generation % 2);
        let older = read(dir.path()).unwrap().unwrap();
        assert_eq!((older.generation, older.next_lease), (1, 1));
    }

    #[test]
    fn a_misdirected_4_mib_write_touches_at_most_one_slot() {
        let (dir, sb) = space();
        let p = dir.path().join(FILES[0]);
        let keep = fs::read(&p).unwrap();
        let fault = 4usize << 20;
        for at in [0, SLOT - BLOCK, SPACING as usize - fault + BLOCK, SPACING as usize] {
            let mut b = keep.clone();
            let end = (at + fault).min(b.len());
            b[at..end].fill(0x6b);
            fs::write(&p, b).unwrap();
            let (slots, _) = read_slots(dir.path()).unwrap();
            assert!(slots[0].iter().any(Option::is_some), "a write from {at} took both slots");
            assert_eq!(read(dir.path()), Ok(Some(sb)));
        }
    }

    #[test]
    fn differing_copies_and_a_missing_file_are_refused() {
        let (dir, sb) = space();
        let p = dir.path().join(FILES[1]);
        let keep = fs::read(&p).unwrap();
        let mut other = sb;
        other.next_lease = 9;
        let at = ((sb.generation % 2) * SPACING) as usize;
        let mut b = keep.clone();
        b[at..at + SLOT].copy_from_slice(&other.encode());
        fs::write(&p, b).unwrap();
        assert!(read(dir.path()).unwrap_err().contains("different contents"));
        fs::remove_file(&p).unwrap();
        assert!(read(dir.path()).unwrap_err().contains("superblock.b is missing"));
    }

    #[test]
    fn restore_copies_a_one_file_generation_to_the_other() {
        let (dir, mut sb) = space();
        let p = dir.path().join(FILES[1]);
        let b_before = fs::read(&p).unwrap();
        write(dir.path(), &mut sb).unwrap();
        fs::write(&p, &b_before).unwrap(); // the write to b never landed
        assert_eq!(read(dir.path()), Ok(Some(sb)));
        restore(dir.path()).unwrap();
        let (slots, _) = read_slots(dir.path()).unwrap();
        let k = (sb.generation % 2) as usize;
        assert!(slots.iter().all(|f| matches!(&f[k], Some((s, _)) if *s == sb)));
    }

    #[test]
    fn a_write_refuses_a_file_missing_or_of_the_wrong_size() {
        let (dir, mut sb) = space();
        for (name, other) in [(FILES[0], FILES[1]), (FILES[1], FILES[0])] {
            let p = dir.path().join(name);
            let o = dir.path().join(other);
            let keep = fs::read(&p).unwrap();
            let other_keep = fs::read(&o).unwrap();
            let mut grown = keep.clone();
            grown.resize(FILE_BYTES as usize + BLOCK, 0);
            for damaged in [keep[..SPACING as usize + SLOT].to_vec(), grown, Vec::new()] {
                if damaged.is_empty() {
                    fs::remove_file(&p).unwrap();
                } else {
                    fs::write(&p, &damaged).unwrap();
                }
                let g = sb.generation;
                let err = write(dir.path(), &mut sb).expect_err("a damaged file was re-created");
                assert!(err.to_string().contains(&format!("{name} is missing or has the wrong size")), "{err}");
                assert_eq!(sb.generation, g);
                assert_eq!(fs::read(&o).unwrap(), other_keep);
                if damaged.is_empty() {
                    assert!(!p.exists());
                } else {
                    assert_eq!(fs::read(&p).unwrap(), damaged);
                }
            }
            fs::write(&p, &keep).unwrap();
        }
        write(dir.path(), &mut sb).unwrap();
    }

    #[test]
    fn a_copy_of_another_format_is_refused_by_name() {
        let (dir, _) = space();
        let p = dir.path().join(FILES[0]);
        let mut b = fs::read(&p).unwrap()[..BLOCK].to_vec(); // a format-1 file: one 4 KiB copy
        b[8..10].copy_from_slice(&1u16.to_le_bytes());
        b[12..16].fill(0);
        let crc = crc32c(&b);
        b[12..16].copy_from_slice(&crc.to_le_bytes());
        fs::write(&p, b).unwrap();
        assert!(read(dir.path()).unwrap_err().contains("has format 1"));
    }

    #[test]
    fn superblock_fields_this_engine_does_not_read_are_foreign() {
        let (dir, sb) = space();
        assert_eq!(foreign_state(dir.path()), Ok(None));
        let at = ((sb.generation % 2) * SPACING) as usize;
        for field in [11, FIELDS_END, SLOT - 1] {
            for name in FILES {
                let p = dir.path().join(name);
                let mut b = fs::read(&p).unwrap();
                b[at..at + SLOT].copy_from_slice(&sb.encode());
                b[at + field] = 1;
                b[at + 12..at + 16].fill(0);
                let crc = crc32c(&b[at..at + SLOT]);
                b[at + 12..at + 16].copy_from_slice(&crc.to_le_bytes());
                fs::write(&p, b).unwrap();
            }
            assert_eq!(foreign_state(dir.path()), Ok(Some("superblock fields".into())), "{field}");
        }
    }

    #[test]
    fn files_cut_short_with_valid_slots_are_refused_not_reinitialized() {
        let (dir, _) = space();
        for name in FILES {
            let p = dir.path().join(name);
            let f = OpenOptions::new().write(true).open(&p).unwrap();
            f.set_len(SPACING + SLOT as u64).unwrap();
        }
        let before: Vec<_> = FILES.iter().map(|n| fs::read(dir.path().join(n)).unwrap()).collect();
        assert!(read(dir.path()).unwrap_err().contains("is missing or has the wrong size"));
        assert_eq!(before, FILES.iter().map(|n| fs::read(dir.path().join(n)).unwrap()).collect::<Vec<_>>());
    }

    #[test]
    fn the_interim_one_copy_layout_is_refused_by_name() {
        let (dir, sb) = space();
        let k = (sb.generation % 2) as usize * SPACING as usize;
        for name in FILES {
            let p = dir.path().join(name);
            let mut b = fs::read(&p).unwrap()[k..k + BLOCK].to_vec();
            b[12..16].fill(0);
            let crc = crc32c(&b);
            b[12..16].copy_from_slice(&crc.to_le_bytes());
            fs::write(&p, b).unwrap();
        }
        assert!(read(dir.path()).unwrap_err().contains("one-copy layout of a format-2 build"));
    }
}
