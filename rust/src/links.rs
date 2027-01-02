//! The number that tells a node's links from those of an earlier run of it (docs/CROSS_NODE_EXCHANGE_DESIGN.md 2.1): each
//! run takes a higher one from a file, in its data directory or beside one in memory.

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::crc32c::crc32c;
use crate::id::le64;
use crate::node::put;
use crate::shard::OpenError;
use crate::wal::strerror;

pub(crate) const FILE: &str = "links_generation";
const MAGIC: &[u8; 4] = b"SNCG";
const VERSION: u32 = 1;

/// Where the numbers come from, as the operator gave it.
#[derive(Clone, Default)]
pub struct From {
    /// None: the data directory's own.
    pub file: Option<PathBuf>,
    /// Below this none is given out.
    pub floor: u64,
    /// The last one of a directory that this one takes the place of.
    pub before: u64,
}

impl From {
    /// A directory that was moved aside takes its number along, and the other groups refuse whatever is not above it.
    pub fn goes_on_from(&mut self, aside: &[PathBuf]) {
        let of = |dir: &PathBuf| read(&fs::read(dir.join(FILE)).ok()?);
        self.before = aside.iter().filter_map(of).max().unwrap_or(0);
    }
}

fn read(b: &[u8]) -> Option<u64> {
    (b.len() >= 24 && b[..8] == head()[..] && b[16..24] == tail(&b[..16])).then(|| le64(&b[8..]))
}

pub(crate) struct Generation {
    at: PathBuf,
    /// The last one given out.
    last: u64,
    stored: bool,
    /// Held against another process with the same file. The directory's own needs none: that is locked.
    _lock: Option<File>,
}

impl Generation {
    /// Reads it. None: there is nowhere to take one from, so no link opens. `fresh`: the space is new, so there was no
    /// earlier run.
    pub fn open(from: &From, dir: Option<&Path>, fresh: bool) -> Result<Option<Generation>, OpenError> {
        let refuse = |m: String| Err(OpenError::Unsupported(format!("links generation: {m}")));
        let Some(at) = from.file.clone().or_else(|| Some(dir?.join(FILE))) else {
            eprintln!(
                "snc: no links generation (no data directory, no --links-generation-file): node links stay closed"
            );
            return Ok(None);
        };
        let shown = at.display();
        let mut lock = None;
        if from.file.is_some() {
            let name = format!("{shown}.lock");
            let f = match File::options().read(true).write(true).create(true).truncate(false).open(&name) {
                Ok(f) => f,
                Err(e) => return refuse(format!("cannot open {name}: {}", strerror(&e))),
            };
            if let Err(e) = f.try_lock() {
                let why = match e {
                    TryLockError::WouldBlock => "Resource temporarily unavailable".into(),
                    TryLockError::Error(e) => strerror(&e),
                };
                return refuse(format!(
                    "{shown} is in use by another engine ({name} is locked: {why}); two allocators on one file could hand \
                     out the same incarnation, refusing to start"
                ));
            }
            lock = Some(f);
        }
        let stored = match fs::read(&at) {
            Ok(b) => match read(&b) {
                None => {
                    return refuse(format!(
                        "{shown} is truncated or corrupt; refusing to start (never reused or reset: restart with \
                         --links-generation-min G after establishing a safe floor)"
                    ));
                }
                last => last,
            },
            Err(e) if e.kind() != ErrorKind::NotFound => {
                return refuse(format!("cannot open {shown}: {}", strerror(&e)));
            }
            Err(_) if !fresh && from.floor == 0 => {
                return refuse(format!(
                    "{shown} is missing in a data directory that already holds state; refusing to guess a lower links \
                     incarnation (peers would refuse it). Restart with --links-generation-min G, G above the highest \
                     incarnation the peers report for this member (GAUGES xnode_highest_incarnation, or their refusal \
                     log)"
                ));
            }
            Err(_) => None,
        };
        let was = stored.unwrap_or(from.before);
        if from.floor > was {
            eprintln!(
                "snc: links generation: raising {shown} from {was} to the operator floor {} (--links-generation-min)",
                from.floor
            );
        }
        let last = was.max(from.floor);
        Ok(Some(Generation { at, last, stored: stored == Some(last), _lock: lock }))
    }

    /// Has what was read, or the floor, on disk.
    pub fn store(&mut self) -> Result<(), OpenError> {
        if !self.stored {
            self.write(self.last).map_err(|_| {
                let what = if self.last == 0 { "cannot create" } else { "cannot store the floor in" };
                OpenError::Unsupported(format!("links generation: {what} {}", self.at.display()))
            })?;
            self.stored = true;
        }
        Ok(())
    }

    /// The next one, on disk before anyone hears of it. None: there is none to be had, and a line says why.
    pub fn next(&mut self) -> Option<u64> {
        let Some(n) = self.last.checked_add(1) else {
            eprintln!("snc: links generation: {} is exhausted", self.at.display());
            return None;
        };
        if let Err(e) = self.write(n) {
            // Of what `put` says, the reason alone, as C++ does.
            let e = e.to_string();
            let why = e.rsplit_once("(os error ").and_then(|e| e.1.strip_suffix(')')?.parse().ok());
            let why = why.map_or(e.clone(), |n| strerror(&io::Error::from_raw_os_error(n)));
            eprintln!("snc: links generation: cannot store {n} in {} ({why}): no links instance", self.at.display());
            return None;
        }
        self.last = n;
        Some(n)
    }

    fn write(&self, n: u64) -> io::Result<()> {
        let mut b = [&head()[..], &n.to_le_bytes()].concat();
        b.extend(tail(&b));
        let (dir, name) = (self.at.parent().unwrap_or(Path::new("")), self.at.file_name().unwrap_or_default());
        put(dir, &name.to_string_lossy(), &b)
    }
}

fn head() -> [u8; 8] {
    let v = VERSION.to_le_bytes();
    std::array::from_fn(|i| if i < 4 { MAGIC[i] } else { v[i - 4] })
}

/// The checksum of what is before it, and four zeros.
fn tail(b: &[u8]) -> [u8; 8] {
    u64::from(crc32c(b)).to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn the_file_has_the_bytes_of_c() {
        let text =
            fs::read_to_string(format!("{}/../tests/vectors/small_files.hex", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let hex = text.split("# links_generation\n").nth(1).unwrap().lines().next().unwrap();
        let want: Vec<u8> =
            (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let dir = TestDir::new("links-generation");
        fs::create_dir_all(dir.path()).unwrap();
        let at = dir.path().join(FILE);
        fs::write(&at, &want).unwrap();
        let mut g = Generation::open(&From::default(), Some(dir.path()), false).unwrap().unwrap();
        assert_eq!((g.last, g.next()), (41, Some(42)));
        g.write(41).unwrap();
        assert_eq!(fs::read(&at).unwrap(), want);
        for bad in [0, 4, 8, 16, 20] {
            let mut b = want.clone();
            b[bad] ^= 1;
            fs::write(&at, b).unwrap();
            assert!(Generation::open(&From::default(), Some(dir.path()), false).is_err(), "{bad}");
        }
    }
}
