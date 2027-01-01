//! The number that tells a node's links from those of an earlier run of it (docs/CROSS_NODE_EXCHANGE_DESIGN.md 2.1): each
//! run takes a higher one from a file, in its data directory or beside one in memory.

use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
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
            Ok(b) if b.len() >= 24 && b[..8] == head()[..] && b[16..24] == tail(&b[..16]) => Some(le64(&b[8..])),
            Ok(_) => {
                return refuse(format!(
                    "{shown} is truncated or corrupt; refusing to start (never reused or reset: restart with \
                     --links-generation-min G after establishing a safe floor)"
                ));
            }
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
        let was = stored.unwrap_or(0);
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
            let mut b = [&head()[..], &self.last.to_le_bytes()].concat();
            b.extend(tail(&b));
            let (dir, name) = (self.at.parent().unwrap_or(Path::new("")), self.at.file_name().unwrap_or_default());
            put(dir, &name.to_string_lossy(), &b).map_err(|_| {
                let what = if self.last == 0 { "cannot create" } else { "cannot store the floor in" };
                OpenError::Unsupported(format!("links generation: {what} {}", self.at.display()))
            })?;
            self.stored = true;
        }
        Ok(())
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
