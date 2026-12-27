//! The Linux calls std does not offer: statfs (file system type), fallocate and the FIEMAP ioctl for the
//! superblock placement check, getifaddrs, clock_gettime, getrandom and listen for the witness, the signal mask and
//! sigwait for the server's clean stop. The crate's only direct system calls.
#![allow(unsafe_code)]

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

unsafe extern "C" {
    fn statfs(path: *const std::ffi::c_char, buf: *mut u64) -> i32;
    fn fallocate(fd: i32, mode: i32, offset: i64, len: i64) -> i32;
    fn ioctl(fd: i32, request: u64, ...) -> i32;
    fn sigemptyset(set: *mut SigSet) -> i32;
    fn sigaddset(set: *mut SigSet, sig: i32) -> i32;
    fn pthread_sigmask(how: i32, set: *const SigSet, old: *mut SigSet) -> i32;
    fn sigwait(set: *const SigSet, sig: *mut i32) -> i32;
}

/// glibc's sigset_t: 1,024 bits.
type SigSet = [u64; 16];
const SIG_BLOCK: i32 = 0;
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

/// Blocks SIGINT, SIGTERM and SIGUSR1 (snc_server's promotion request, nothing to a primary) in this
/// thread and the threads it starts from now on.
pub fn block_stop_signals() {
    let set = signals(&[SIGINT, SIGTERM, SIGUSR1]);
    assert_eq!(unsafe { pthread_sigmask(SIG_BLOCK, &set, std::ptr::null_mut()) }, 0);
}

/// Returns once the process is sent SIGINT or SIGTERM, blocked by `block_stop_signals`.
pub fn wait_stop_signal() {
    let mut sig = 0;
    assert_eq!(unsafe { sigwait(&signals(&[SIGINT, SIGTERM]), &mut sig) }, 0);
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
    const CLOCK_MONOTONIC: i32 = 1;
    let mut t = [0i64; 2];
    // Fails only for a clock that does not exist.
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut t) };
    t[0] as u64 * 1_000_000_000 + t[1] as u64
}

unsafe extern "C" {
    fn getrandom(out: *mut u64, len: usize, flags: u32) -> isize;
    fn listen(fd: i32, backlog: i32) -> i32;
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

/// Changes how many connections wait unaccepted; std asks for 128.
pub fn set_backlog(l: &std::net::TcpListener, n: i32) -> io::Result<()> {
    if unsafe { listen(l.as_raw_fd(), n) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
