//! The Linux calls std does not offer: statfs (file system type), fallocate and the FIEMAP ioctl for the
//! superblock placement check, getifaddrs, clock_gettime, getrandom, close and _exit for the witness, the signal mask and
//! sigwait for the server's clean stop, epoll, the listen backlog, SO_LINGER, CPU affinity and priority for the shard loop and its helpers. The
//! crate's only direct system calls.
#![allow(unsafe_code)]

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::Duration;

unsafe extern "C" {
    fn statfs(path: *const std::ffi::c_char, buf: *mut u64) -> i32;
    fn fallocate(fd: i32, mode: i32, offset: i64, len: i64) -> i32;
    fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
    fn ioctl(fd: i32, request: u64, ...) -> i32;
    fn sigemptyset(set: *mut SigSet) -> i32;
    fn sigaddset(set: *mut SigSet, sig: i32) -> i32;
    fn pthread_sigmask(how: i32, set: *const SigSet, old: *mut SigSet) -> i32;
    fn sigwait(set: *const SigSet, sig: *mut i32) -> i32;
    fn epoll_create1(flags: i32) -> i32;
    fn epoll_ctl(epfd: i32, op: i32, fd: i32, event: *mut EpollEvent) -> i32;
    fn epoll_wait(epfd: i32, events: *mut EpollEvent, max: i32, timeout_ms: i32) -> i32;
    fn eventfd(init: u32, flags: i32) -> i32;
    fn setsockopt(fd: i32, level: i32, name: i32, value: *const i32, len: u32) -> i32;
    fn sched_getaffinity(pid: i32, size: usize, mask: *mut u64) -> i32;
    fn sched_setaffinity(pid: i32, size: usize, mask: *const u64) -> i32;
    fn setpriority(which: u32, who: u32, nice: i32) -> i32;
}

/// glibc's sigset_t: 1,024 bits.
type SigSet = [u64; 16];
const SIG_BLOCK: i32 = 0;
const SIG_SETMASK: i32 = 2;
const SIGINT: i32 = 2;
const SIGUSR1: i32 = 10;
const SIGTERM: i32 = 15;

fn signals(sigs: &[i32]) -> SigSet {
    let mut set = [0; 16];
    unsafe { sigemptyset(&mut set) };
    for &s in sigs {
        assert_eq!(unsafe { sigaddset(&mut set, s) }, 0);
    }
    set
}

/// Blocks SIGINT, SIGTERM and SIGUSR1 (a promotion) in this
/// thread and the threads it starts from now on.
pub fn block_stop_signals() {
    let set = signals(&[SIGINT, SIGTERM, SIGUSR1]);
    assert_eq!(unsafe { pthread_sigmask(SIG_BLOCK, &set, std::ptr::null_mut()) }, 0);
}

/// The threads that `start` starts take no signal that asks for a stop or a promotion.
pub fn deaf<T>(start: impl FnOnce() -> T) -> T {
    let mut old = [0; 16];
    let set = signals(&[SIGINT, SIGTERM, SIGUSR1]);
    assert_eq!(unsafe { pthread_sigmask(SIG_BLOCK, &set, &mut old) }, 0);
    let started = start();
    assert_eq!(unsafe { pthread_sigmask(SIG_SETMASK, &old, std::ptr::null_mut()) }, 0);
    started
}

/// Waits for one of the signals that `block_stop_signals` blocks. Whether it asks for a promotion, else for a stop.
pub fn wait_signal() -> bool {
    let mut sig = 0;
    assert_eq!(unsafe { sigwait(&signals(&[SIGINT, SIGTERM, SIGUSR1]), &mut sig) }, 0);
    sig == SIGUSR1
}

pub const EPOLLIN: u32 = 0x1;
pub const EPOLLOUT: u32 = 0x4;
pub const EPOLLERR: u32 = 0x8;
pub const EPOLLHUP: u32 = 0x10;
pub const EPOLLRDHUP: u32 = 0x2000;
pub const EPOLLONESHOT: u32 = 1 << 30;
const EPOLL_CLOEXEC: i32 = 0o2_000_000;
const EFD_CLOEXEC_NONBLOCK: i32 = 0o2_004_000;
const EPOLL_CTL_ADD: i32 = 1;
const EPOLL_CTL_DEL: i32 = 2;
const EPOLL_CTL_MOD: i32 = 3;

#[repr(C)]
#[cfg_attr(target_arch = "x86_64", repr(packed))]
#[derive(Clone, Copy)]
struct EpollEvent {
    events: u32,
    token: u64,
}

fn check(r: i32) -> io::Result<i32> {
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) }
}

/// A level-triggered epoll set.
pub struct Epoll(OwnedFd);

impl Epoll {
    pub fn new() -> io::Result<Epoll> {
        let fd = check(unsafe { epoll_create1(EPOLL_CLOEXEC) })?;
        Ok(Epoll(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    fn ctl(&self, op: i32, fd: i32, events: u32, token: u64) -> io::Result<()> {
        let mut e = EpollEvent { events, token };
        check(unsafe { epoll_ctl(self.0.as_raw_fd(), op, fd, &mut e) }).map(drop)
    }

    pub fn add(&self, fd: i32, events: u32, token: u64) -> io::Result<()> {
        self.ctl(EPOLL_CTL_ADD, fd, events, token)
    }

    pub fn modify(&self, fd: i32, events: u32, token: u64) -> io::Result<()> {
        self.ctl(EPOLL_CTL_MOD, fd, events, token)
    }

    pub fn delete(&self, fd: i32) -> io::Result<()> {
        self.ctl(EPOLL_CTL_DEL, fd, 0, 0)
    }

    pub fn fd(&self) -> i32 {
        self.0.as_raw_fd()
    }

    /// Up to 64 ready (token, events), after at most `wait` (rounded up to a millisecond; None: no limit).
    pub fn wait(&self, wait: Option<Duration>) -> io::Result<Vec<(u64, u32)>> {
        let ms = wait.map_or(-1, |w| i32::try_from(w.as_nanos().div_ceil(1_000_000)).unwrap_or(i32::MAX));
        let mut e = [EpollEvent { events: 0, token: 0 }; 64];
        match check(unsafe { epoll_wait(self.0.as_raw_fd(), e.as_mut_ptr(), e.len() as i32, ms) }) {
            Ok(n) => Ok(e[..n as usize].iter().map(|e| (e.token, e.events)).collect()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}

/// An eventfd: any write makes it readable, a read clears it.
pub fn event() -> io::Result<File> {
    let fd = check(unsafe { eventfd(0, EFD_CLOEXEC_NONBLOCK) })?;
    Ok(unsafe { File::from_raw_fd(fd) })
}

type CpuSet = [u64; 16];

/// The CPUs this thread may run on. A CPU quota does not narrow it.
pub fn allowed_cpus() -> io::Result<Vec<usize>> {
    let mut set: CpuSet = [0; 16];
    check(unsafe { sched_getaffinity(0, size_of::<CpuSet>(), set.as_mut_ptr()) })?;
    Ok((0..1024).filter(|c| set[c / 64] >> (c % 64) & 1 == 1).collect())
}

/// Keeps this thread, and those it starts from now on, on one CPU.
pub fn pin_to_cpu(cpu: usize) -> io::Result<()> {
    pin_to(&[cpu])
}

pub fn pin_to(cpus: &[usize]) -> io::Result<()> {
    let mut set: CpuSet = [0; 16];
    for cpu in cpus {
        *set.get_mut(cpu / 64).ok_or(io::ErrorKind::InvalidInput)? |= 1 << (cpu % 64);
    }
    check(unsafe { sched_setaffinity(0, size_of::<CpuSet>(), set.as_ptr()) }).map(drop)
}

/// Of this thread alone. Not being able to is no error.
pub fn set_nice(nice: i32) {
    const PRIO_PROCESS: u32 = 0;
    unsafe { setpriority(PRIO_PROCESS, 0, nice) };
}

const FS_IOC_FIEMAP: u64 = 0xC020_660B;
const FIEMAP_FLAG_SYNC: u32 = 1;
const FIEMAP_EXTENT_LAST: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub logical: u64,
    pub physical: u64,
    pub length: u64,
    pub flags: u32,
}

/// The file system type (`f_type`) of the file system holding `path`.
pub fn fs_type(path: &Path) -> io::Result<u64> {
    let c = CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let mut buf = [0u64; 16];
    if unsafe { statfs(c.as_ptr(), buf.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buf[0])
}

/// The first data at or after `from`, where the filesystem can tell; None if only a hole is left.
pub fn next_data(f: &File, from: u64) -> Option<u64> {
    const SEEK_DATA: i32 = 3;
    const ENXIO: i32 = 6;
    let at = unsafe { lseek(f.as_raw_fd(), from as i64, SEEK_DATA) };
    match u64::try_from(at) {
        Ok(at) => Some(at),
        Err(_) if io::Error::last_os_error().raw_os_error() == Some(ENXIO) => None,
        Err(_) => Some(from),
    }
}

/// Allocates `len` bytes from offset 0 (mode 0: the file grows to at least `len`).
pub fn allocate(f: &File, len: u64) -> io::Result<()> {
    let len = i64::try_from(len).map_err(io::Error::other)?;
    if unsafe { fallocate(f.as_raw_fd(), 0, 0, len) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The file's extents over `[0, len)`, synced first.
pub fn extents(f: &File, len: u64) -> io::Result<Vec<Extent>> {
    const BATCH: usize = 64;
    let mut out = Vec::new();
    let mut start = 0u64;
    loop {
        // struct fiemap (32 bytes) and BATCH struct fiemap_extent (56 bytes each), as u64 words.
        let mut buf = vec![0u64; 4 + 7 * BATCH];
        buf[0] = start;
        buf[1] = len - start;
        buf[2] = u64::from(FIEMAP_FLAG_SYNC);
        buf[3] = BATCH as u64;
        if unsafe { ioctl(f.as_raw_fd(), FS_IOC_FIEMAP, buf.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mapped = (buf[2] >> 32) as usize;
        if mapped == 0 {
            break;
        }
        let mut last = false;
        for i in 0..mapped.min(BATCH) {
            let e = &buf[4 + 7 * i..4 + 7 * (i + 1)];
            let x = Extent { logical: e[0], physical: e[1], length: e[2], flags: e[5] as u32 };
            start = x.logical + x.length;
            last |= x.flags & FIEMAP_EXTENT_LAST != 0;
            out.push(x);
        }
        if last || start >= len {
            break;
        }
    }
    Ok(out)
}

unsafe extern "C" {
    fn getifaddrs(list: *mut *mut Ifaddrs) -> i32;
    fn freeifaddrs(list: *mut Ifaddrs);
}

/// The head of struct ifaddrs, up to the last field read here.
#[repr(C)]
struct Ifaddrs {
    next: *mut Ifaddrs,
    name: *mut std::ffi::c_char,
    flags: u32,
    addr: *const SockaddrIn,
}

#[repr(C)]
struct SockaddrIn {
    family: u16,
    port: u16,
    addr: [u8; 4],
}

/// The IPv4 addresses of this machine's interfaces, also of those that are down.
pub fn interface_addresses() -> io::Result<Vec<Ipv4Addr>> {
    const AF_INET: u16 = 2;
    let mut list = std::ptr::null_mut();
    if unsafe { getifaddrs(&mut list) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut out = Vec::new();
    let mut next = list;
    // The list and what it points at live until freeifaddrs; only the family of an address is read
    // before it is known to be a sockaddr_in.
    while let Some(i) = unsafe { next.as_ref() } {
        if !i.addr.is_null() && unsafe { (*i.addr).family } == AF_INET {
            out.push(Ipv4Addr::from(unsafe { (*i.addr).addr }));
        }
        next = i.next;
    }
    unsafe { freeifaddrs(list) };
    Ok(out)
}

unsafe extern "C" {
    fn clock_gettime(clock: i32, out: *mut [i64; 2]) -> i32;
}

/// CLOCK_MONOTONIC in nanoseconds: one clock for every process on this host.
pub fn monotonic_ns() -> u64 {
    clock_ns(1)
}

/// CLOCK_BOOTTIME: it goes on while the machine sleeps, and no one can set it.
pub fn boot_ns() -> u64 {
    clock_ns(7)
}

fn clock_ns(clock: i32) -> u64 {
    let mut t = [0i64; 2];
    // Fails only for a clock that does not exist.
    unsafe { clock_gettime(clock, &mut t) };
    t[0] as u64 * 1_000_000_000 + t[1] as u64
}

unsafe extern "C" {
    fn getrandom(out: *mut u64, len: usize, flags: u32) -> isize;
    fn listen(fd: i32, backlog: i32) -> i32;
    #[link_name = "close"]
    fn close_fd(fd: i32) -> i32;
    fn _exit(status: i32) -> !;
}

/// std drops a file without looking at the error.
pub fn close(f: File) -> io::Result<()> {
    if unsafe { close_fd(f.into_raw_fd()) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Ends the process at once: no exit handler runs beside the other threads.
pub fn exit_now(status: i32) -> ! {
    unsafe { _exit(status) }
}

/// Needs no file descriptor, unlike /dev/urandom.
pub fn random_u64() -> u64 {
    let mut r = 0;
    // Up to 256 bytes are never cut short; only a signal before the pool is ready interrupts it.
    while unsafe { getrandom(&mut r, 8, 0) } != 8 {
        let e = io::Error::last_os_error();
        assert!(e.kind() == io::ErrorKind::Interrupted, "getrandom: {e}");
    }
    r
}

/// Closed, it sends nothing more, not even what it took, and tells the other end so.
pub fn reset_on_close(s: &std::net::TcpStream) -> io::Result<()> {
    const SOL_SOCKET: i32 = 1;
    const SO_LINGER: i32 = 13;
    let at_once = [1i32, 0];
    check(unsafe { setsockopt(s.as_raw_fd(), SOL_SOCKET, SO_LINGER, at_once.as_ptr(), 8) }).map(|_| ())
}

/// Changes how many connections wait unaccepted; std asks for 128.
pub fn set_backlog(l: &std::net::TcpListener, n: i32) -> io::Result<()> {
    if unsafe { listen(l.as_raw_fd(), n) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
