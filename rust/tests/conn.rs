//! tests/test_conn_set.cpp's cases for the Rust connection set, driven from this thread with no engine.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::thread::sleep;
use std::time::Duration;

use snc_core::conn::{ConnId, Conns, HEADER, Handler, OUT_HARD, Ran, Waker};

const ANSWER: usize = HEADER + 8192;

struct Server {
    conns: Conns,
    at: std::net::SocketAddr,
    app: App,
}

#[derive(Default)]
struct App {
    /// Requests run, and those answered later.
    run: u64,
    defer: bool,
    owed: Vec<(ConnId, u64)>,
}

impl Handler for App {
    fn run(&mut self, c: ConnId, f: &[u8], out: &mut Vec<u8>) -> Ran {
        self.run += 1;
        if self.defer {
            self.owed.push((c, req_id(f)));
        } else {
            out.extend(answer(req_id(f)));
        }
        if self.defer { Ran::Later } else { Ran::Answered }
    }
}

fn answer(req_id: u64) -> Vec<u8> {
    let mut a = vec![0x5a; ANSWER];
    a[..4].copy_from_slice(&(ANSWER as u32).to_le_bytes());
    a[16..24].copy_from_slice(&req_id.to_le_bytes());
    a
}

fn req_id(f: &[u8]) -> u64 {
    u64::from_le_bytes(f[16..24].try_into().unwrap())
}

fn frames(first: u64, n: u64) -> Vec<u8> {
    let mut out = vec![0; n as usize * HEADER];
    for (i, f) in (first..).zip(out.chunks_mut(HEADER)) {
        f[..4].copy_from_slice(&(HEADER as u32).to_le_bytes());
        f[16..24].copy_from_slice(&i.to_le_bytes());
    }
    out
}

impl Server {
    fn new(defer: bool) -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        Server { conns: Conns::new(l, Waker::new().unwrap()).unwrap(), at, app: App { defer, ..App::default() } }
    }

    fn turn(&mut self) -> bool {
        let did = self.conns.poll(Some(Duration::ZERO), &mut self.app).unwrap();
        self.conns.flush(&mut self.app);
        did
    }

    /// Turns until nothing has been ready for 20 ms.
    fn settle(&mut self) {
        let mut quiet = 0;
        for _ in 0..20_000 {
            quiet = if self.turn() { 0 } else { quiet + 1 };
            if quiet == 100 {
                return;
            }
            sleep(Duration::from_micros(200));
        }
        panic!("the server keeps waking with nothing to do");
    }

    fn dial(&self) -> TcpStream {
        let s = TcpStream::connect(self.at).unwrap();
        s.set_nonblocking(true).unwrap();
        s
    }

    /// Reads whole answers until `want` or the end, sending the rest of `req` as the socket takes it.
    fn drain(&mut self, mut s: &TcpStream, want: usize, mut req: &[u8]) -> Vec<u64> {
        let (mut ids, mut buf, mut chunk) = (Vec::new(), Vec::new(), vec![0; 1 << 16]);
        let mut idle = 0;
        while ids.len() < want && idle < 20_000 {
            push(s, &mut req);
            self.turn();
            match s.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    idle = 0;
                    buf.extend_from_slice(&chunk[..n]);
                    let whole = buf.len() / ANSWER * ANSWER;
                    ids.extend(buf[..whole].chunks(ANSWER).map(req_id));
                    buf.drain(..whole);
                }
                Err(e) => {
                    assert_eq!(e.kind(), ErrorKind::WouldBlock);
                    idle += 1;
                    sleep(Duration::from_micros(50));
                }
            }
        }
        ids
    }

    /// True once the server closed `s`; answers still on the way are read past.
    fn closed(&mut self, mut s: &TcpStream) -> bool {
        let mut chunk = vec![0; 1 << 16];
        (0..20_000).any(|_| {
            self.turn();
            sleep(Duration::from_micros(50));
            match s.read(&mut chunk) {
                Ok(n) => n == 0,
                Err(e) => e.kind() != ErrorKind::WouldBlock,
            }
        })
    }
}

fn push(mut s: &TcpStream, req: &mut &[u8]) {
    if !req.is_empty() {
        *req = &req[s.write(req).unwrap_or(0)..];
    }
}

/// A client that sends without reading gets no more run past the soft bound and no longer wakes the server, which
/// still serves others. Once it reads, all it sent is answered in order, also after it shut its side.
fn unread(half_close: bool) {
    let mut s = Server::new(false);
    let n = if half_close { 4096 } else { 65536 };
    let all = frames(0, n);
    let mut req = &all[..];
    let slow = s.dial();
    for _ in 0..2000 {
        push(&slow, &mut req);
        s.turn();
    }
    if half_close {
        assert!(req.is_empty());
        slow.shutdown(Shutdown::Write).unwrap();
    }
    s.settle();
    assert!(s.app.run < n, "ran all {n} requests of a client that reads nothing");
    assert_eq!(s.conns.len(), 1);

    let other = s.dial();
    (&other).write_all(&frames(n, 1)).unwrap();
    assert_eq!(s.drain(&other, 1, &[]), [n]);
    drop(other);

    assert!(s.drain(&slow, n as usize, req).into_iter().eq(0..n));
    if half_close {
        assert!(s.closed(&slow));
    }
    drop(slow);
    s.settle();
    assert!(s.conns.is_empty());
}

#[test]
fn a_client_that_does_not_read_is_held_back() {
    unread(false);
}

#[test]
fn a_client_that_shut_its_side_unread_gets_every_answer() {
    unread(true);
}

#[test]
fn answers_owed_past_the_hard_bound_close_the_client() {
    let mut s = Server::new(true);
    let n = 2 * OUT_HARD / ANSWER;
    let all = frames(0, n as u64);
    let mut req = &all[..];
    let slow = s.dial();
    while s.app.owed.len() < n {
        push(&slow, &mut req);
        s.turn();
    }
    for (c, id) in std::mem::take(&mut s.app.owed) {
        s.conns.respond(c, &answer(id));
    }
    assert!(s.conns.is_empty());
    assert!(s.closed(&slow));
}

#[test]
fn answers_after_the_client_shut_its_side_reach_it() {
    let mut s = Server::new(true);
    let c = s.dial();
    (&c).write_all(&frames(0, 20)).unwrap();
    c.shutdown(Shutdown::Write).unwrap();
    s.settle();
    assert_eq!((s.app.owed.len(), s.conns.len()), (20, 1));
    for (c, id) in std::mem::take(&mut s.app.owed) {
        s.conns.respond(c, &answer(id));
    }
    assert!(s.drain(&c, 20, &[]).into_iter().eq(0..20));
    assert!(s.closed(&c));
}

#[test]
fn an_answer_for_a_closed_client_reaches_nobody() {
    let mut s = Server::new(true);
    let gone = s.dial();
    (&gone).write_all(&frames(7, 1)).unwrap();
    s.settle();
    drop(gone);
    s.settle();
    // The first is half-closed, so it is still owed its answer; a reset ends it.
    let (c, id) = s.app.owed.pop().unwrap();
    s.conns.respond(c, &answer(id));
    s.settle();
    assert!(s.conns.is_empty());
    let next = s.dial();
    s.settle();
    assert_eq!(s.conns.len(), 1); // in the same place
    s.conns.respond(c, &answer(id));
    s.settle();
    assert_eq!((&next).read(&mut [0; 1]).unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[test]
fn a_bad_length_closes_the_client() {
    for len in [0, 8, HEADER as u32 - 1, HEADER as u32 + (64 << 10) + 1] {
        let mut s = Server::new(false);
        let c = s.dial();
        (&c).write_all(&len.to_le_bytes()).unwrap();
        assert!(s.closed(&c), "{len}");
    }
}

#[test]
fn a_frame_in_pieces_runs_once_whole() {
    let mut s = Server::new(false);
    let c = s.dial();
    let mut f = vec![0; HEADER + (64 << 10)];
    let len = f.len() as u32;
    f[..4].copy_from_slice(&len.to_le_bytes());
    for piece in [&f[..3], &f[3..40], &f[40..60_000]] {
        (&c).write_all(piece).unwrap();
        s.settle();
        assert_eq!(s.app.run, 0);
    }
    assert_eq!(s.drain(&c, 1, &f[60_000..]), [0]);
}

#[test]
fn a_poll_accepts_sixteen_and_leaves_the_rest_to_the_next() {
    let mut s = Server::new(false);
    let _clients: Vec<_> = (0..40).map(|_| s.dial()).collect();
    for now in [16, 32, 40] {
        assert!(s.turn());
        assert_eq!(s.conns.len(), now);
    }
}

#[test]
fn answers_go_out_in_the_order_they_are_ready() {
    let mut s = Server::new(true);
    let c = s.dial();
    (&c).write_all(&frames(0, 20)).unwrap();
    s.settle();
    for (c, id) in std::mem::take(&mut s.app.owed).into_iter().rev() {
        s.conns.respond(c, &answer(id));
    }
    assert!(s.drain(&c, 20, &[]).into_iter().eq((0..20).rev()));
}
