//! The control plane's line protocol: one request line, one reply line, then the connection closes.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::sys::{interface_addresses, set_backlog};
use crate::tls::{self, Stream};
use crate::trace;

const MAX_LINE: usize = 1 << 28;
const WRITE_STALL: Duration = Duration::from_secs(5);

/// HOST:PORT with a nonempty host and a port of 1 to 65535.
pub fn host_port(s: &str) -> Option<(&str, u16)> {
    let (host, port) = s.rsplit_once(':')?;
    if host.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) || port.len() > 5 {
        return None;
    }
    port.parse().ok().filter(|p| *p != 0).map(|p| (host, p))
}

pub fn resolve(host: &str) -> Option<Ipv4Addr> {
    (host, 0).to_socket_addrs().ok()?.find_map(|a| match a {
        SocketAddr::V4(a) => Some(*a.ip()),
        SocketAddr::V6(_) => None,
    })
}

/// A peer as its operator named it, "HOST:PORT", and where that is.
#[derive(Clone, Debug)]
pub struct Endpoint {
    pub name: String,
    pub addr: SocketAddrV4,
}

/// Whether a connection to `ip` reaches this machine. Interfaces are listed, not test-bound: with
/// net.ipv4.ip_nonlocal_bind=1 any address binds.
pub fn is_this_machine(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_unspecified() || interface_addresses().is_ok_and(|a| a.contains(&ip))
}

/// Listens with C++'s queue of 16: with std's 128 a flood of idle connections takes every descriptor.
pub fn listen(at: (Ipv4Addr, u16)) -> io::Result<TcpListener> {
    let l = TcpListener::bind(at)?;
    set_backlog(&l, 16)?;
    Ok(l)
}

/// Reads one line, without its newline, within `timeout`.
pub fn read_line(s: &mut Stream, timeout: Duration) -> io::Result<Vec<u8>> {
    read_by(s, Instant::now() + timeout).map(|(line, _)| line)
}

/// A line, and whether anything came after it.
fn read_by(s: &mut Stream, by: Instant) -> io::Result<(Vec<u8>, bool)> {
    let mut line = Vec::new();
    let mut buf = [0u8; 16384];
    while line.len() < MAX_LINE {
        s.socket().set_read_timeout(Some(left(by)?))?;
        let n = match s.read(&mut buf) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if let Some(nl) = buf[..n].iter().position(|b| *b == b'\n') {
            line.extend_from_slice(&buf[..nl]);
            return Ok((line, nl + 1 != n));
        }
        line.extend_from_slice(&buf[..n]);
    }
    Err(io::ErrorKind::InvalidData.into())
}

fn left(by: Instant) -> io::Result<Duration> {
    let left = by.saturating_duration_since(Instant::now());
    if left.is_zero() { Err(io::ErrorKind::TimedOut.into()) } else { Ok(left) }
}

pub fn write_line(s: &mut Stream, line: &[u8]) -> io::Result<()> {
    s.socket().set_write_timeout(Some(WRITE_STALL))?;
    s.write_all(&[line, b"\n"].concat())?;
    s.flush()
}

fn write_by(s: &mut Stream, line: &[u8], by: Instant) -> io::Result<()> {
    let line = [line, b"\n"].concat();
    let mut rest = &line[..];
    while !rest.is_empty() {
        s.socket().set_write_timeout(Some(left(by)?))?;
        match s.write(rest) {
            Ok(n) => rest = &rest[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    s.flush()
}

/// `line` out and a line back on a connection that stays: nothing may follow the reply.
pub(super) fn exchange(s: &mut Stream, line: &[u8], by: Instant) -> io::Result<Vec<u8>> {
    write_by(s, line, by)?;
    let (reply, more) = read_by(s, by)?;
    if more { Err(io::ErrorKind::InvalidData.into()) } else { Ok(reply) }
}

/// Sends `line` and returns the reply line. An error means the outcome is unknown, never "not executed".
pub fn ask(to: SocketAddrV4, line: &[u8], timeout: Duration) -> io::Result<Vec<u8>> {
    let by = Instant::now() + timeout;
    let reply = (|| {
        let mut s = tls::dial(to, by)?;
        write_by(&mut s, line, by)?;
        read_by(&mut s, by)
    })();
    trace::asked(line, to.port(), "oneshot", reply.is_ok());
    reply.map(|(reply, _)| reply)
}
