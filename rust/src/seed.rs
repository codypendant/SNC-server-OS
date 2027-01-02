//! Seeding a standby (docs/REPLICATION.md; src/core/seed.cpp): a node sends the files of its last checkpoint; the
//! standby makes a directory of them and gets the rest over its replication link.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, SocketAddrV4, TcpListener, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::ckpt::{self, Manifest, Progress};
use crate::id::le64;
use crate::lease::FIRST_BLOCK_LEASE;
use crate::node::{self, failed};
use crate::replica::{Line, u32_at};
use crate::shard::{Config, OpenError};
use crate::space::{self, Superblock};
use crate::tls::{self, Chan, Port, Stream};
use crate::wal::{self, fault};

const MAGIC: &[u8; 8] = b"SNCSEED4";
const REQUEST: usize = 32;
const HEADER: usize = 80;
const FILE: usize = 16;

/// Why there is no seed; a C++ node may also say that it has no checkpoint yet. `NOT_YET`: ask again.
const SPACE: u32 = 1;
const NOT_YET: u32 = 3;
const AUTHORITY: u32 = 4;

const PATIENCE: Duration = Duration::from_secs(60);
/// A connection says what it wants at once.
const REQUEST_IN: Duration = Duration::from_secs(1);
const LOG_KEPT: Duration = Duration::from_secs(3600);

/// What a node may send, and what stays because of it.
#[derive(Default)]
pub(crate) struct Seeds(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    /// As last written.
    sb: Option<Superblock>,
    /// The checkpoint on its way.
    sending: Option<u64>,
    /// Of each stream, from where the log stays until the standby is past it. 0: nowhere.
    log: Vec<u64>,
    until: Option<Instant>,
}

/// What a checkpoint may not let go of.
#[derive(Default)]
pub(crate) struct Kept {
    pub checkpoint: Option<u64>,
    /// Of each stream, the first LSN that a standby may still want; `u64::MAX` for none.
    pub log: Vec<u64>,
}

impl Seeds {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap()
    }

    pub fn open(&self, sb: Superblock) {
        self.lock().sb = Some(sb);
    }

    /// The space has a new checkpoint. `wants`: for a standby. `holds`: what the one that is linked has shown to hold.
    pub fn committed(&self, sb: Superblock, wants: &[AtomicU64], holds: &[AtomicU64]) -> Kept {
        let mut all = self.lock();
        all.sb = Some(sb);
        let over = all.until.is_none_or(|t| Instant::now() > t);
        all.log.resize(wants.len(), 0);
        let one = |((wants, holds), log): ((&AtomicU64, &AtomicU64), &mut u64)| {
            if over || holds.load(Relaxed) >= *log {
                *log = 0;
            }
            let wants = wants.load(Relaxed);
            if *log == 0 { wants } else { wants.min(*log) }
        };
        let log = wants.iter().zip(holds).zip(&mut all.log).map(one).collect();
        Kept { checkpoint: all.sending, log }
    }

    /// Picks the last checkpoint, which stays until `sent`, or says why not.
    fn begin(&self, dir: &Path, uuid: &[u8], authority: u64, line: &Line, node: &Progress) -> (u32, Superblock) {
        let mut all = self.lock();
        let sb = all.sb.expect("an open space");
        let known = line.known.lock().unwrap();
        let why = match () {
            _ if uuid != [0; 16] && uuid != sb.uuid => SPACE,
            _ if authority == 0 || authority != line.authority => AUTHORITY,
            _ if node.standby.load(Relaxed) && !known.verified => NOT_YET,
            _ if !node.record.lets_seed(sb.term) => NOT_YET,
            _ if known.history.is_none() => NOT_YET,
            _ => 0,
        };
        if why == 0 {
            all.sending = Some(sb.active_ckpt);
            let m = Manifest::read(dir, sb.active_ckpt, &sb.uuid);
            for (log, start) in all.log.iter_mut().zip(m.iter().flat_map(|m| &m.start_lsn)) {
                *log = if *log == 0 { *start } else { *start.min(log) };
            }
            all.until = Some(Instant::now() + LOG_KEPT);
        }
        (why, sb)
    }

    fn sent(&self, dir: &Path, seq: u64) {
        let mut all = self.lock();
        all.sending = None;
        if all.sb.is_some_and(|sb| sb.active_ckpt != seq) {
            let _ = fs::remove_dir_all(ckpt::dir_of(dir, seq)); // else the next checkpoint tries
        }
    }
}

fn timeouts(s: &Stream, t: Duration) -> io::Result<()> {
    let s = s.socket();
    s.set_read_timeout(Some(t)).and_then(|_| s.set_write_timeout(Some(t)))
}

/// Serves the node's checkpoints on `at`, one standby after another.
pub(crate) fn serve(at: SocketAddrV4, dir: &Path, line: Arc<Line>, progress: Arc<Progress>) -> Result<(), OpenError> {
    let refused = |_| OpenError::Unsupported(format!("cannot listen for seeds on {at}"));
    let listener = TcpListener::bind(at).map_err(refused)?;
    progress.seeds.lock().log.resize(progress.keep.len(), 0);
    let dir = dir.to_owned();
    let mut port = Port::new(listener, "seed", Chan::Seed, tls::MEMBER)?;
    let run = move || {
        loop {
            match port.accept() {
                Ok(one) => drop(answer(one.s, &dir, &line, &progress)),
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
    };
    thread::Builder::new().name("seed".into()).spawn(run)?;
    Ok(())
}

fn answer(mut s: Stream, dir: &Path, line: &Line, progress: &Progress) -> io::Result<()> {
    let seeds = &progress.seeds;
    let by = Instant::now() + REQUEST_IN;
    let mut r = [0; REQUEST];
    s.read_exact_by(&mut r[..8], by)?;
    if r[..8] != *MAGIC {
        return Ok(());
    }
    s.read_exact_by(&mut r[8..], by)?;
    timeouts(&s, PATIENCE)?;
    let (why, sb) = seeds.begin(dir, &r[8..24], le64(&r[24..]), line, progress);
    let head = |files: u32| {
        [
            &MAGIC[..],
            &why.to_le_bytes(),
            &files.to_le_bytes(),
            &sb.uuid,
            &sb.active_ckpt.to_le_bytes(),
            &sb.next_lease.to_le_bytes(),
            &sb.term.to_le_bytes(),
            &line.known.lock().unwrap().history.unwrap_or_default(),
            &line.authority.to_le_bytes(),
        ]
        .concat()
    };
    if why != 0 {
        return s.write_all(&head(0)).and_then(|_| s.flush());
    }
    let seq = sb.active_ckpt;
    let r = send(&mut s, &ckpt::dir_of(dir, seq), head);
    eprintln!("snc: seed of checkpoint {seq} {}", if r.is_ok() { "sent" } else { "failed" });
    seeds.sent(dir, seq);
    r
}

fn send(s: &mut Stream, from: &Path, head: impl Fn(u32) -> Vec<u8>) -> io::Result<()> {
    let names = fs::read_dir(from)?.map(|e| Ok(e?.file_name())).collect::<io::Result<Vec<_>>>()?;
    let names: Vec<&str> = names.iter().filter_map(|n| n.to_str()).filter(|n| !n.contains(".tmp")).collect();
    s.write_all(&head(names.len() as u32))?;
    for name in names {
        let mut f = File::open(from.join(name))?;
        let size = f.metadata()?.len();
        s.write_all(&[&(name.len() as u32).to_le_bytes()[..], &[0; 4], &size.to_le_bytes(), name.as_bytes()].concat())?;
        copy(&mut f, s, size)?;
    }
    s.flush()?;
    s.read_exact(&mut [0]) // it has all of it on its disk
}

fn copy(from: &mut impl Read, to: &mut impl Write, size: u64) -> io::Result<()> {
    if io::copy(&mut from.take(size), to)? == size { Ok(()) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}

/// What the other node said it sends.
struct Offer {
    files: u32,
    uuid: [u8; 16],
    seq: u64,
    next_lease: u64,
    term: u64,
    history: [u8; 16],
    authority: u64,
}

fn no(why: impl Into<String>) -> OpenError {
    OpenError::Unsupported(format!("seed: {}", why.into()))
}

/// Makes `dir`, which holds no data, a standby's with the last checkpoint of the node at `from`. The superblock comes
/// last: a directory without it is not seeded.
pub(crate) fn fetch(dir: &Path, from: &str, authority: u64, cfg: &Config) -> Result<(), OpenError> {
    let (mut s, o) = ask(from, cfg.uuid.unwrap_or_default(), authority)?;
    if o.authority == 0 || o.authority != authority {
        return Err(no("the primary names another lease authority (L1-E)"));
    }
    if o.term == u64::MAX {
        return Err(no("the primary's term is not a valid one"));
    }
    if (2..=FIRST_BLOCK_LEASE).contains(&o.next_lease) {
        return Err(no("the primary minted IDs from its own counter (AD-1): not seeded from it"));
    }
    let to = ckpt::dir_of(dir, o.seq);
    wal::make_dirs(&to)?;
    let cut = |_| no("transfer failed");
    let mut total = 0;
    for _ in 0..o.files {
        let mut head = [0; FILE];
        s.read_exact(&mut head).map_err(cut)?;
        let (len, size) = (u32_at(&head, 0) as usize, le64(&head[8..]));
        let mut name = vec![0; if len > 255 { 0 } else { len }];
        s.read_exact(&mut name).map_err(cut)?;
        let name = String::from_utf8(name).ok().filter(|n| !n.is_empty() && !n.starts_with('.') && !n.contains('/'));
        let path = to.join(name.ok_or_else(|| no("transfer failed"))?);
        let mut f =
            fault("seed-create").and_then(|_| File::create(&path)).map_err(failed("seed: cannot create", &path))?;
        receive(&mut s, &mut f, size)?;
        fault("seed-sync").and_then(|_| f.sync_all()).map_err(failed("seed: fsync failed", &path))?;
        total += size;
    }
    wal::sync_dir(&to)?;
    wal::sync_dir(&dir.join("ckpt"))?;
    if o.history == [0; 16] {
        return Err(OpenError::Storage("seed: the primary sent no history (AFR-R-33)".into()));
    }
    node::write_history(dir, &(o.history, Vec::new()))?;
    node::write_authority(dir, o.authority)?;
    // The log that the checkpoint asks for, still empty (rule E, docs/RUST_STAGE2_DESIGN.md).
    let m = Manifest::read(dir, o.seq, &o.uuid).map_err(|_| no("transfer failed"))?;
    node::write_fence(dir, cfg.io_fence_adopt)?;
    for (stream, &start) in (0..).zip(&m.start_lsn) {
        wal::make_dirs(&wal::stream_dir(dir, stream))?;
        wal::new_segment(dir, stream, &o.uuid, start, cfg.segment_bytes)?;
    }
    let mut sb = Superblock::new(o.uuid);
    (sb.next_lease, sb.active_ckpt, sb.term, sb.lease_authority) = (o.next_lease, o.seq, o.term, o.authority);
    space::remove_files(dir)?;
    space::create_files(dir)?;
    space::require_placement(dir, cfg.allow_unchecked).map_err(OpenError::Placement)?;
    space::write(dir, &mut sb)?;
    let _ = s.write_all(&[1]).and_then(|_| s.flush());
    let mib = total as f64 / f64::from(1 << 20);
    let from = from.rsplit('@').next().unwrap_or(from);
    eprintln!("snc: seeded from {from}: checkpoint {}, {} files, {mib:.1} MiB", o.seq, o.files);
    Ok(())
}

fn receive(s: &mut Stream, f: &mut File, mut left: u64) -> Result<(), OpenError> {
    let mut b = vec![0; 1 << 20];
    while left > 0 {
        let n = left.min(b.len() as u64) as usize;
        s.read_exact(&mut b[..n]).map_err(|_| no("transfer failed"))?;
        fault("seed-write").and_then(|_| f.write_all(&b[..n])).map_err(|e| {
            OpenError::Io(io::Error::new(
                e.kind(),
                format!("seed: write failed (os error {})", e.raw_os_error().unwrap_or(0)),
            ))
        })?;
        left -= n as u64;
    }
    Ok(())
}

/// Asks until the other node has started, and is ready to send.
fn ask(from: &str, uuid: [u8; 16], authority: u64) -> Result<(Stream, Offer), OpenError> {
    let (name, from) = from.split_once('@').unwrap_or(("", from));
    if !from.contains(':') {
        return Err(OpenError::Unsupported("seed_from takes host:port".into()));
    }
    let v4 = |a| if let SocketAddr::V4(a) = a { Some(a) } else { None };
    let at = from.to_socket_addrs().ok().and_then(|mut all| all.find_map(v4));
    let at = at.ok_or_else(|| no(format!("cannot resolve {from}")))?;
    if !tls::may_dial(*at.ip()) {
        return Err(no(format!("{from} is not loopback, and without --tls-dir every channel is loopback only")));
    }
    let request = [&MAGIC[..], &uuid, &authority.to_le_bytes()].concat();
    for _ in 0..300 {
        let connect = || {
            (0..600).find_map(|_| {
                let s = TcpStream::connect(at);
                if s.is_err() {
                    thread::sleep(Duration::from_millis(100));
                }
                s.ok()
            })
        };
        let Some(s) = connect() else { break };
        let mut s = tls::connect(s, Chan::Seed, name, Instant::now() + tls::SHAKE)
            .map_err(|why| no(format!("TLS to {from}: {why}")))?;
        let mut h = [0; HEADER];
        let answered = timeouts(&s, PATIENCE)
            .and_then(|_| s.write_all(&request))
            .and_then(|_| s.flush())
            .and_then(|_| s.read_exact_by(&mut h, Instant::now() + PATIENCE))
            .and_then(|_| timeouts(&s, PATIENCE));
        if answered.is_err() || h[..8] != *MAGIC {
            return Err(no(format!("no answer from {from}")));
        }
        let of = |at: usize| le64(&h[at..]);
        match u32_at(&h, 8) {
            0 => {
                let (files, offered) = (u32_at(&h, 12), h[16..32].try_into().unwrap());
                if uuid != [0; 16] && offered != uuid {
                    return Err(no("the primary is another space"));
                }
                let history = h[56..72].try_into().unwrap();
                let o = Offer {
                    files,
                    uuid: offered,
                    seq: of(32),
                    next_lease: of(40),
                    term: of(48),
                    history,
                    authority: of(72),
                };
                return Ok((s, o));
            }
            NOT_YET => thread::sleep(Duration::from_millis(200)),
            SPACE => return Err(no("the primary is another space")),
            AUTHORITY => return Err(no("the primary names another lease authority (L1-E)")),
            _ => return Err(no("the primary has no checkpoint yet")),
        }
    }
    Err(no(format!("cannot connect to {from} (or it never served a seed)")))
}
