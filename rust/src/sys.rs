//! The Linux calls the superblock placement check needs and std does not offer: statfs (file
//! system type), fallocate, and the FIEMAP ioctl. The crate's only direct system calls.
#![allow(unsafe_code)]

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

unsafe extern "C" {
    fn statfs(path: *const std::ffi::c_char, buf: *mut u64) -> i32;
    fn fallocate(fd: i32, mode: i32, offset: i64, len: i64) -> i32;
    fn ioctl(fd: i32, request: u64, ...) -> i32;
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
