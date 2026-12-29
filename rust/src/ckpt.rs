//! Checkpoints (docs/formats/CHECKPOINT.md): one part for each stream, the manifest that names them, and the switch of
//! the superblock to them (spec section 12, steps 1 to 5; CC-1 to CC-5).

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::thread;
use std::time::Duration;

use crate::crc32c::crc32c;
use crate::id::{ObjectId, SLOTS};
use crate::node::{failed, put};
use crate::shard::{OpenError, Shard, owner};
use crate::space::{self, Superblock};
use crate::types::CATALOG;
use crate::wal::{self, BLOCK, FILE_HEADER, FORMAT, MAX_SHARDS, RecType, Record, fatal, fault, sync_dir};
use crate::xxh3::{Xxh3, hash};

const PART_MAGIC: &[u8; 8] = b"SNCCKP01";
const MANIFEST_MAGIC: &[u8; 8] = b"SNCMANI1";
/// Bytes of a part that are written together.
pub(crate) const CHUNK: usize = 1 << 20;
/// Chunks that wait for the disk.
const WINDOW: usize = 1;

/// Every stream's file: its number is its place in the manifest.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Part {
    pub objects: u64,
    pub bytes: u64,
    pub digest: u64,
}

/// One entry of `start_lsn` and one of `parts` for each shard.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Manifest {
    pub seq: u64,
    /// Of the slot map: how often the number of shards changed.
    pub epoch: u32,
    /// Where the replay of each stream begins.
    pub start_lsn: Vec<u64>,
    pub parts: Vec<Part>,
}

fn dir_of(dir: &Path, seq: u64) -> PathBuf {
    dir.join("ckpt").join(format!("{seq:016x}"))
}

fn part_path(ckpt: &Path, stream: u16) -> PathBuf {
    ckpt.join(format!("part-{stream:03}.ckpt"))
}

/// Fields of a manifest, one after another.
struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn num(&mut self, bytes: usize) -> Option<u64> {
        let mut b = [0; 8];
        b[..bytes].copy_from_slice(self.take(bytes)?);
        Some(u64::from_le_bytes(b))
    }
}

type Type = (u32, u16, Vec<u8>);

impl Manifest {
    pub fn shards(&self) -> u16 {
        self.parts.len() as u16
    }

    pub fn encode(&self, uuid: &[u8; 16]) -> Vec<u8> {
        let n = self.shards();
        let mut b = [&MANIFEST_MAGIC[..], &FORMAT.to_le_bytes(), &self.seq.to_le_bytes(), uuid].concat();
        b.extend([&n.to_le_bytes()[..], &self.epoch.to_le_bytes(), &n.to_le_bytes()].concat());
        b.extend((0..SLOTS as u16).flat_map(|slot| (slot % n).to_le_bytes()));
        b.extend(u32::from(n).to_le_bytes());
        b.extend(self.start_lsn.iter().flat_map(|l| l.to_le_bytes()));
        b.extend((CATALOG.len() as u32).to_le_bytes());
        for (id, ver, name) in CATALOG {
            b.extend([&id.to_le_bytes()[..], &ver.to_le_bytes(), &(name.len() as u16).to_le_bytes()].concat());
            b.extend(name.as_bytes());
        }
        b.extend(u32::from(n).to_le_bytes());
        for (s, p) in (0u16..).zip(&self.parts) {
            b.extend(s.to_le_bytes());
            b.extend([p.objects, p.bytes, p.digest].iter().flat_map(|v| v.to_le_bytes()));
        }
        b.extend(crc32c(&b).to_le_bytes());
        b
    }

    /// The manifest of checkpoint `seq` of the space `uuid`, and the types it was written with. Nothing if a byte of it
    /// is wrong, or it does not describe one stream and one part for each shard under the one slot map there is.
    fn decode(b: &[u8], seq: u64, uuid: &[u8; 16]) -> Option<(Manifest, Vec<Type>)> {
        let (body, crc) = b.split_last_chunk::<4>()?;
        if *crc != crc32c(body).to_le_bytes() {
            return None;
        }
        let mut i = In(body);
        let head =
            i.take(8)? == MANIFEST_MAGIC && i.num(2)? == u64::from(FORMAT) && i.num(8)? == seq && i.take(16)? == uuid;
        let n = i.num(2)?;
        let epoch = i.num(4)? as u32;
        if !head || n == 0 || n > u64::from(MAX_SHARDS) || i.num(2)? != n {
            return None;
        }
        for slot in 0..SLOTS as u64 {
            if i.num(2)? != slot % n {
                return None;
            }
        }
        if i.num(4)? != n {
            return None;
        }
        let start_lsn = (0..n).map(|_| i.num(8)).collect::<Option<_>>()?;
        let types = (0..i.num(4)?)
            .map(|_| {
                let (id, ver, len) = (i.num(4)?, i.num(2)?, i.num(2)?);
                Some((id as u32, ver as u16, i.take(len as usize)?.to_vec()))
            })
            .collect::<Option<_>>()?;
        if i.num(4)? != n {
            return None;
        }
        let part = |s| {
            let its = i.num(2)? == s;
            its.then_some(Part { objects: i.num(8)?, bytes: i.num(8)?, digest: i.num(8)? })
        };
        let parts = (0..n).map(part).collect::<Option<_>>()?;
        i.0.is_empty().then_some((Manifest { seq, epoch, start_lsn, parts }, types))
    }

    pub fn read(dir: &Path, seq: u64, uuid: &[u8; 16]) -> Result<Manifest, OpenError> {
        let file = read_file(&dir_of(dir, seq).join("manifest"))?;
        let Some((m, types)) = file.and_then(|b| Manifest::decode(&b, seq, uuid)) else {
            return Err(OpenError::Storage("superblock names a checkpoint with no valid manifest".into()));
        };
        for (id, ver, name) in types {
            if !CATALOG.iter().any(|t| (t.0, t.1, t.2.as_bytes()) == (id, ver, &name)) {
                let name = String::from_utf8_lossy(&name);
                return Err(OpenError::Unsupported(format!(
                    "type catalog mismatch for type {id} ({name}): refusing to start"
                )));
            }
        }
        Ok(m)
    }

    /// Delivers the images of stream `s`.
    pub fn load(&self, dir: &Path, s: u16, uuid: &[u8; 16], mut f: impl FnMut(&Record)) -> Result<(), OpenError> {
        let path = part_path(&dir_of(dir, self.seq), s);
        let bad = |what: &str| Err(OpenError::Storage(format!("{what}: {}", path.display())));
        let Some(b) = read_file(&path)? else { return bad("missing checkpoint part") };
        let Some((head, body)) = b.split_at_checked(BLOCK) else { return bad("short checkpoint part") };
        if wal::header_ok(PART_MAGIC, head, s, uuid).is_none_or(|(_, seq)| seq != self.seq) {
            return bad("bad checkpoint part header");
        }
        let want = self.parts[usize::from(s)];
        let differs = || Err(OpenError::Storage("checkpoint part differs from its manifest".into()));
        if body.len() as u64 != want.bytes || hash(body) != want.digest {
            return differs();
        }
        let (mut rest, mut objects) = (body, 0);
        while !rest.is_empty() {
            let Some((r, len)) = wal::decode(rest) else { return bad("corrupt checkpoint part") };
            if r.rec_type != RecType::Image {
                return bad("non-image in part");
            }
            f(&r);
            objects += 1;
            rest = &rest[len..];
        }
        if objects == want.objects { Ok(()) } else { differs() }
    }
}

/// None if it cannot be opened, as in C++.
fn read_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let Ok(mut f) = File::open(path) else { return Ok(None) };
    let mut b = Vec::new();
    f.read_to_end(&mut b).map_err(failed("read failed:", path))?;
    Ok(Some(b))
}

/// A checkpoint being written: nothing names it yet.
#[derive(Clone)]
pub struct Place {
    path: PathBuf,
    seq: u64,
    uuid: [u8; 16],
    /// The directory stays this engine's until the last part is closed.
    _lock: Arc<File>,
}

/// A part that is written and synced.
pub struct Done {
    stream: u16,
    start_lsn: u64,
    part: Part,
}

/// The way to the thread that writes one part, so that no shard waits for the disk.
pub(crate) struct PartFile {
    to: SyncSender<(Vec<u8>, u64)>,
    /// Buffers to use again.
    back: Receiver<Vec<u8>>,
    end: Sender<()>,
}

impl PartFile {
    /// Any error ends the process, before anything names the checkpoint (C7): the one before stays in force.
    pub fn new(at: &Place, stream: u16, start_lsn: u64, done: Sender<Done>) -> PartFile {
        let (to, chunks) = sync_channel::<(Vec<u8>, u64)>(WINDOW);
        let (end, ended) = channel();
        let (free, back) = channel();
        let at = at.clone();
        let write = move || {
            let path = part_path(&at.path, stream);
            let shown = path.display();
            let mut head = vec![0; BLOCK];
            head[..FILE_HEADER].copy_from_slice(&wal::file_header(PART_MAGIC, stream, start_lsn, &at.uuid, at.seq));
            let mut f = fault("part-create")
                .and_then(|_| File::create(&path))
                .unwrap_or_else(|e| fatal(&format!("creating checkpoint part {shown}"), e));
            let mut put = |b: &[u8]| {
                let r = fault("part-write").and_then(|_| f.write_all(b));
                r.unwrap_or_else(|e| fatal(&format!("writing checkpoint part {shown}"), e));
            };
            put(&head);
            let (mut part, mut digest) = (Part::default(), Xxh3::default());
            for (b, objects) in chunks {
                digest.update(&b);
                put(&b);
                part.bytes += b.len() as u64;
                part.objects += objects;
                let _ = free.send(b);
            }
            if ended.recv().is_err() {
                return; // the shard is gone
            }
            let r = fault("part-sync").and_then(|_| f.sync_all());
            r.unwrap_or_else(|e| fatal(&format!("syncing checkpoint part {shown}"), e));
            part.digest = digest.finish();
            let _ = done.send(Done { stream, start_lsn, part });
        };
        thread::Builder::new()
            .name(format!("ckpt-{stream}"))
            .spawn(write)
            .unwrap_or_else(|e| fatal("starting a checkpoint", e));
        PartFile { to, back, end }
    }

    /// Hands over a chunk and what it counts, or gives it back: the disk has enough to do.
    pub fn write(&self, chunk: Vec<u8>, objects: u64) -> Result<Vec<u8>, Vec<u8>> {
        match self.to.try_send((chunk, objects)) {
            Ok(()) => {
                let mut empty = self.back.try_recv().unwrap_or_default();
                empty.clear();
                Ok(empty)
            }
            Err(TrySendError::Full((b, _)) | TrySendError::Disconnected((b, _))) => Err(b),
        }
    }

    /// To be called once the log is durable up to everything the part holds (CC-3).
    pub fn finish(self) {
        let _ = self.end.send(());
    }
}

/// Appends the object as a part holds it.
pub(crate) fn image(chunk: &mut Vec<u8>, r: &Record) {
    let at = chunk.len();
    chunk.resize(at + wal::record_size(r.payload.len()), 0);
    wal::encode(r, &mut chunk[at..]);
}

/// Where the next checkpoint goes: an empty directory, whatever one cut short had left there.
fn place(dir: &Path, sb: &Superblock, lock: &Arc<File>) -> io::Result<Place> {
    let seq = sb.active_ckpt + 1;
    let path = dir_of(dir, seq);
    match fs::remove_dir_all(&path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    wal::make_dirs(&path)?;
    Ok(Place { path, seq, uuid: sb.uuid, _lock: lock.clone() })
}

/// Makes the parts the space's checkpoint (C6): its files durable under their names, then the manifest, then the
/// superblock, and only then go the older one and the log segments below this one's start (C10), which are counted.
fn commit(dir: &Path, sb: &mut Superblock, epoch: u32, at: &Place, mut parts: Vec<Done>) -> io::Result<u64> {
    parts.sort_unstable_by_key(|d| d.stream);
    sync_dir(&at.path)?;
    let start_lsn = parts.iter().map(|d| d.start_lsn).collect();
    let m = Manifest { seq: at.seq, epoch, start_lsn, parts: parts.iter().map(|d| d.part).collect() };
    put(&at.path, "manifest", &m.encode(&sb.uuid))?;
    let all = dir.join("ckpt");
    sync_dir(&all)?;
    sb.active_ckpt = at.seq;
    space::write(dir, sb)?;
    for e in fs::read_dir(&all)? {
        let name = e?.file_name();
        let seq = name.to_str().and_then(|n| u64::from_str_radix(n, 16).ok());
        if seq.is_some_and(|q| q < at.seq && dir_of(dir, q) == all.join(&name)) {
            // One that stays is tried again next time.
            let _ = fault("ckpt-remove").and_then(|_| fs::remove_dir_all(all.join(name)));
        }
    }
    sync_dir(&all)?;
    parts.iter().map(|d| wal::reclaim(dir, d.stream, &sb.uuid, d.start_lsn)).sum()
}

/// The first checkpoint of a new space: nothing in it, and every stream begins at LSN 1.
pub(crate) fn first(dir: &Path, sb: &mut Superblock, shards: u16, lock: &Arc<File>) -> io::Result<()> {
    let at = place(dir, sb, lock)?;
    let (done, parts) = channel();
    for s in 0..shards {
        PartFile::new(&at, s, 1, done.clone()).finish();
    }
    drop(done);
    commit(dir, sb, 1, &at, parts.iter().collect()).map(drop)
}

/// Takes the checkpoints of a space that is open: the one writer of its superblock.
pub struct Checkpointer {
    dir: PathBuf,
    sb: Superblock,
    shards: u16,
    epoch: u32,
    lock: Arc<File>,
    /// How long the start's own checkpoint took, if it needed one.
    pub first: Option<Duration>,
}

impl Checkpointer {
    pub(crate) fn new(dir: &Path, sb: Superblock, shards: u16, epoch: u32, lock: Arc<File>) -> Checkpointer {
        Checkpointer { dir: dir.to_owned(), sb, shards, epoch, lock, first: None }
    }

    /// `begin` has every shard begin its part (`Shard::begin_checkpoint`). Returns once the checkpoint is the space's, with
    /// the number of objects in it and of log segments it let go.
    pub fn take(&mut self, begin: impl FnOnce(&Place, Sender<Done>)) -> (u64, u64) {
        let at = place(&self.dir, &self.sb, &self.lock).unwrap_or_else(|e| fatal("starting a checkpoint", e));
        let (done, parts) = channel();
        begin(&at, done);
        let parts: Vec<Done> = parts.iter().take(self.shards.into()).collect();
        if parts.len() < self.shards.into() {
            return (0, 0); // a shard is gone
        }
        let objects = parts.iter().map(|d| d.part.objects).sum();
        let r = commit(&self.dir, &mut self.sb, self.epoch, &at, parts);
        (objects, r.unwrap_or_else(|e| fatal("checkpoint", e)))
    }

    /// `take`, with shards no thread serves yet.
    pub fn take_from(&mut self, shards: &mut [Shard]) -> (u64, u64) {
        self.take(|at, done| {
            shards.iter_mut().for_each(|s| s.begin_checkpoint(at, done.clone()));
            drop(done);
            for s in shards {
                while s.checkpointing() {
                    s.commit();
                    if !s.step_checkpoint() {
                        thread::yield_now();
                    }
                }
            }
        })
    }
}

/// The shard that owns an object must be the one whose files hold it.
pub(crate) fn check_owner(id: ObjectId, stream: u16, shards: u16) -> Result<(), OpenError> {
    if owner(id, shards) == stream {
        return Ok(());
    }
    Err(OpenError::Storage("record in the wrong shard's stream".into()))
}
