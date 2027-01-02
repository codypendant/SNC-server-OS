//! A server as its own process, for the readers of its sockets.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::common::wire::ask;
use crate::plane::Plane;
use crate::{LIMIT, MEMORY_KB, scratch};
use snc_core::testdir::{ID, TestDir, free_ports, lease_flags};

pub const SHARDS: u16 = 2;

pub struct Server {
    child: Child,
    start: Command,
    pub dir: TestDir,
    pub port: u16,
}

impl Server {
    /// Alone, with `SHARDS` shards.
    pub fn start(tag: &str, flags: &[&str]) -> Server {
        let shards = ["--shards".into(), SHARDS.to_string()];
        let all = lease_flags().into_iter().chain(shards).chain(flags.iter().map(|f| f.to_string()));
        Server::with(tag, &all.collect::<Vec<_>>())
    }

    /// Node 1 of a cluster whose control plane is that stand-in.
    pub fn in_cluster(tag: &str, plane: &Plane, flags: &[&str]) -> Server {
        let of = ["--control", &plane.at, "--node-id", "1", "--lease-authority", &format!("{ID:x}")];
        Server::with(tag, &of.iter().chain(flags).map(|f| f.to_string()).collect::<Vec<_>>())
    }

    /// A standby with `SHARDS` shards of the space `uuid`, whose links are at `port` + SHARDS + 1.
    pub fn standby(tag: &str, uuid: &str) -> Server {
        let port = free_ports(2 * SHARDS + 1);
        let of = [lease_flags().to_vec(), ["--shards".into(), SHARDS.to_string()].into()].concat();
        let own = ["--standby".into(), (port + SHARDS + 1).to_string(), "--space-uuid".into(), uuid.into()];
        Server::at(tag, port, &[of, own.into()].concat())
    }

    fn with(tag: &str, flags: &[String]) -> Server {
        Server::at(tag, free_ports(SHARDS + 1), flags)
    }

    fn at(tag: &str, port: u16, flags: &[String]) -> Server {
        let dir = scratch(tag, 0);
        let log = fs::File::create(dir.path().with_extension("log")).unwrap();
        let mut start = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"));
        start
            .args(["--port", &port.to_string()])
            .args(["--admin-port", &(port + SHARDS).to_string(), "--data-dir"])
            .arg(dir.path())
            .args(flags)
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log);
        Server { child: start.spawn().unwrap(), start, dir, port }.up()
    }

    fn up(mut self) -> Server {
        let by = Instant::now() + Duration::from_secs(20);
        while TcpStream::connect(("127.0.0.1", self.admin())).is_err() {
            assert!(self.child.try_wait().unwrap().is_none() && Instant::now() < by, "{}", self.log());
            sleep(Duration::from_millis(20));
        }
        self
    }

    /// It ended itself, and said why last. Starts it again.
    pub fn again(mut self, why: &str) -> Server {
        let status = self.child.wait().unwrap();
        children_within(MEMORY_KB);
        let log = self.log();
        let last = log.lines().last().unwrap_or("");
        assert!(status.signal() == Some(6) && last.contains(why), "{status}: {last}");
        self.child = self.start.spawn().unwrap();
        self.up()
    }

    pub fn admin(&self) -> u16 {
        self.port + SHARDS
    }

    pub fn log(&self) -> String {
        fs::read_to_string(self.dir.path().with_extension("log")).unwrap()
    }

    /// It still serves, never held too much, and a stop ends it as always. Its directory is left.
    pub fn end(mut self) -> TestDir {
        assert!(!ask(self.admin(), "STATUS").is_empty(), "{}", self.log());
        assert!(Command::new("kill").arg(self.child.id().to_string()).status().unwrap().success());
        let status = self.child.wait().unwrap();
        println!("the servers held at most {} KiB", children_within(MEMORY_KB));
        let log = self.log();
        assert!(status.success() && !log.contains("panicked"), "{status}: {log}");
        fs::remove_file(self.dir.path().with_extension("log")).unwrap();
        std::mem::replace(&mut self.dir, TestDir::at(Path::new("/dev/shm/snc-rs-none").into()))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

unsafe extern "C" {
    fn getrusage(who: i32, out: *mut [i64; 18]) -> i32;
}

/// The most memory, in KiB, that any child ever held that has been waited for, also one that was started again or killed.
fn children_within(limit: u64) -> u64 {
    const RUSAGE_CHILDREN: i32 = -1;
    let mut r = [0; 18];
    assert_eq!(unsafe { getrusage(RUSAGE_CHILDREN, &mut r) }, 0);
    let most = r[4] as u64; // ru_maxrss
    assert!((1..limit).contains(&most), "a child held {most} KiB");
    most
}

#[test]
fn a_child_that_held_much_is_not_forgotten() {
    let run = |what| assert!(Command::new("sh").args(["-c", what]).status().unwrap().success());
    run("head -c 300000000 /dev/zero | tail -c 290000000 > /dev/null");
    run("true");
    assert!(std::panic::catch_unwind(|| children_within(250_000)).is_err());
    children_within(MEMORY_KB);
}

pub fn dial(port: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_nodelay(true).unwrap();
    s.set_read_timeout(Some(LIMIT)).unwrap();
    s
}

/// What the other end says to `parts`, sent one after another, until it ends the connection. `close`: nothing more
/// comes from this end.
pub fn until_closed(port: u16, parts: &[&[u8]], close: bool) -> Vec<u8> {
    let mut s = dial(port);
    for p in parts {
        if s.write_all(p).is_err() {
            break; // it was closed before all was sent
        }
    }
    if close {
        let _ = s.shutdown(Shutdown::Write);
    }
    let mut said = Vec::new();
    match s.read_to_end(&mut said) {
        Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset) => {}
        r => drop(r.expect("the connection ends")),
    }
    said
}
