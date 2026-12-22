//! The superblock (spec section 12; C++ `Superblock`): two 4 KiB copies written alternately; the
//! valid copy with the highest generation wins, and the active copy is never overwritten (C6).

use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::FileExt;
use std::path::Path;

use crate::crc32c::crc32c;
use crate::id::le64;
use crate::wal::{BLOCK, FORMAT, sync_dir};

const MAGIC: &[u8; 8] = b"SNCSUPR1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Superblock {
    pub generation: u64,
    pub uuid: [u8; 16],
    pub next_lease: u64,
    pub active_ckpt: u64,
}

impl Superblock {
    fn encode(&self) -> Vec<u8> {
        let mut b = vec![0u8; BLOCK];
        b[..8].copy_from_slice(MAGIC);
        b[8..10].copy_from_slice(&FORMAT.to_le_bytes());
        b[16..24].copy_from_slice(&self.generation.to_le_bytes());
        b[24..40].copy_from_slice(&self.uuid);
        b[40..48].copy_from_slice(&self.next_lease.to_le_bytes());
        b[48..56].copy_from_slice(&self.active_ckpt.to_le_bytes());
        let crc = crc32c(&b);
        b[12..16].copy_from_slice(&crc.to_le_bytes());
        b
    }

    fn decode(mut b: Vec<u8>) -> Option<Superblock> {
        if b.len() != BLOCK || &b[..8] != MAGIC || b[8..10] != FORMAT.to_le_bytes() {
            return None;
        }
        let crc = u32::from_le_bytes(b[12..16].try_into().unwrap());
        b[12..16].fill(0);
        (crc32c(&b) == crc).then(|| Superblock {
            generation: le64(&b[16..]),
            uuid: b[24..40].try_into().unwrap(),
            next_lease: le64(&b[40..]),
            active_ckpt: le64(&b[48..]),
        })
    }
}

fn copy_name(generation: u64) -> &'static str {
    if generation % 2 == 1 { "superblock.b" } else { "superblock.a" }
}

/// The newest valid copy. A copy of another format, valid otherwise, is an error (R-32), not an
/// absent copy.
pub fn read(dir: &Path) -> Result<Option<Superblock>, String> {
    let mut best: Option<Superblock> = None;
    for n in ["superblock.a", "superblock.b"] {
        let Ok(b) = fs::read(dir.join(n)) else { continue };
        if b.len() == BLOCK && &b[..8] == MAGIC && b[8..10] != FORMAT.to_le_bytes() {
            let mut c = b.clone();
            c[12..16].fill(0);
            if crc32c(&c) == u32::from_le_bytes(b[12..16].try_into().unwrap()) {
                let v = u16::from_le_bytes(b[8..10].try_into().unwrap());
                return Err(format!("superblock copy {n} has format {v}; this build reads only {FORMAT}"));
            }
        }
        if let Some(sb) = Superblock::decode(b).filter(|sb| best.as_ref().is_none_or(|x| sb.generation > x.generation))
        {
            best = Some(sb);
        }
    }
    Ok(best)
}

/// Writes `sb` with the next generation into the copy that is not the active one, synced.
pub fn write(dir: &Path, sb: &mut Superblock) -> io::Result<()> {
    sb.generation += 1;
    let path = dir.join(copy_name(sb.generation));
    let created = !path.exists();
    let f = OpenOptions::new().write(true).create(true).truncate(false).open(&path)?;
    f.write_all_at(&sb.encode(), 0)?;
    f.sync_all()?;
    if created {
        sync_dir(dir)?;
    }
    Ok(())
}

pub fn random_uuid() -> io::Result<[u8; 16]> {
    let mut u = [0u8; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut u)?;
    Ok(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_valid_copy_wins_and_a_damaged_one_is_skipped() {
        let dir = crate::testdir::TestDir::new("sb");
        fs::create_dir_all(dir.path()).unwrap();
        let mut sb = Superblock { generation: 0, uuid: [7; 16], next_lease: 1, active_ckpt: 0 };
        write(dir.path(), &mut sb).unwrap();
        sb.next_lease = 2;
        write(dir.path(), &mut sb).unwrap();
        assert_eq!(read(dir.path()), Ok(Some(sb)));
        let newest = dir.path().join(copy_name(sb.generation));
        let mut b = fs::read(&newest).unwrap();
        b[41] ^= 1;
        fs::write(&newest, b).unwrap();
        let older = read(dir.path()).unwrap().unwrap();
        assert_eq!((older.generation, older.next_lease), (1, 1));
    }

    #[test]
    fn a_copy_of_another_format_is_refused_by_name() {
        let dir = crate::testdir::TestDir::new("sbfmt");
        fs::create_dir_all(dir.path()).unwrap();
        let mut sb = Superblock { generation: 0, uuid: [7; 16], next_lease: 1, active_ckpt: 0 };
        write(dir.path(), &mut sb).unwrap();
        let p = dir.path().join(copy_name(sb.generation));
        let mut b = fs::read(&p).unwrap();
        b[8..10].copy_from_slice(&1u16.to_le_bytes());
        b[12..16].fill(0);
        let crc = crc32c(&b);
        b[12..16].copy_from_slice(&crc.to_le_bytes());
        fs::write(&p, b).unwrap();
        assert!(read(dir.path()).unwrap_err().contains("has format 1"));
    }
}
