use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use snc_core::account::{self, OP_DEPOSIT, OP_GET_BALANCE, OP_WITHDRAW, TYPE_ID};
use snc_core::testdir::TestDir;
use snc_core::{ObjectId, Status};

struct Server(Child, u16);

impl Server {
    fn start(dir: &TestDir) -> Server {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let child = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"))
            .args(["--shards", "1", "--leases", "127.0.0.1:1", "--lease-authority", "1"])
            .args(["--port", &port.to_string(), "--data-dir"])
            .arg(dir.path().join("data"))
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let s = Server(child, port);
        for _ in 0..200 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return s;
            }
            sleep(Duration::from_millis(25));
        }
        panic!("server did not start");
    }

    fn connect(&self) -> TcpStream {
        TcpStream::connect(("127.0.0.1", self.1)).unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn frame(kind: u8, flags: u8, op: u32, req_id: u64, target: ObjectId, expected: u64, args: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    f.extend_from_slice(&((48 + args.len()) as u32).to_le_bytes());
    f.extend_from_slice(&[kind, flags, 0, 0]);
    f.extend_from_slice(&op.to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes());
    f.extend_from_slice(&req_id.to_le_bytes());
    f.extend_from_slice(&target.to_bytes());
    f.extend_from_slice(&expected.to_le_bytes());
    f.extend_from_slice(args);
    f
}

#[derive(Debug)]
struct Resp {
    flags: u8,
    status: u16,
    app_code: u16,
    req_id: u64,
    id: ObjectId,
    version: u64,
    body: Vec<u8>,
}

fn read_resp(s: &mut TcpStream) -> Resp {
    let mut h = [0u8; 48];
    s.read_exact(&mut h).unwrap();
    let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    assert_eq!(h[4], 16);
    let mut body = vec![0u8; len - 48];
    s.read_exact(&mut body).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes(h[i..i + 2].try_into().unwrap());
    let u64_at = |i: usize| u64::from_le_bytes(h[i..i + 8].try_into().unwrap());
    assert_eq!((u16_at(10), u32::from_le_bytes(h[12..16].try_into().unwrap())), (0, 1));
    Resp {
        flags: h[5],
        status: u16_at(6),
        app_code: u16_at(8),
        req_id: u64_at(16),
        id: ObjectId::from_bytes(&h[24..40]),
        version: u64_at(40),
        body,
    }
}

fn call(s: &mut TcpStream, f: Vec<u8>) -> Resp {
    s.write_all(&f).unwrap();
    read_resp(s)
}

fn balance(s: &mut TcpStream, id: ObjectId) -> Option<i64> {
    let r = call(s, frame(1, 0, OP_GET_BALANCE, 0, id, 0, &[]));
    (r.status == Status::Ok as u16).then(|| i64::from_le_bytes(r.body[..8].try_into().unwrap()))
}

#[test]
fn wire_ops_pipelined_and_durable_across_kill() {
    let dir = TestDir::new("server");
    let srv = Server::start(&dir);
    let mut s = srv.connect();

    let t = call(&mut s, frame(4, 0, 0, 7, ObjectId::NULL, 0, &[]));
    assert_eq!((t.status, t.req_id, t.body.len()), (0, 7, 8 + 2 * 4096));
    assert_eq!((&t.body[..4], &t.body[4..6]), (&1u32.to_le_bytes()[..], &1u16.to_le_bytes()[..]));
    assert!(t.body[6..].iter().all(|&b| b == 0));

    let n = 64u64;
    let mut out = Vec::new();
    for i in 0..n {
        out.extend(frame(2, 0, TYPE_ID, i, ObjectId::NULL, 0, &account::create_args(100, i, b"a@b", b"n")));
    }
    s.write_all(&out).unwrap();
    let ids: Vec<ObjectId> = (0..n)
        .map(|i| {
            let r = read_resp(&mut s);
            assert_eq!((r.status, r.req_id, r.version, r.flags & 1), (0, i, 1, 1));
            r.id
        })
        .collect();

    out.clear();
    for (i, id) in ids.iter().enumerate() {
        out.extend(frame(1, 0, OP_DEPOSIT, i as u64, *id, 0, &account::amount_args(i as i64 + 1, 0)));
    }
    s.write_all(&out).unwrap();
    for i in 0..n {
        let r = read_resp(&mut s);
        assert_eq!((r.status, r.req_id, r.id, r.version, r.flags & 1), (0, i, ids[i as usize], 2, 1));
    }

    let r = call(&mut s, frame(1, 0, OP_WITHDRAW, 1, ids[0], 0, &account::amount_args(1000, 0)));
    assert_eq!((r.status, r.app_code, r.version), (Status::App as u16, account::APP_INSUFFICIENT_FUNDS, 2));
    let r = call(&mut s, frame(1, 0, OP_DEPOSIT, 1, ids[0], 1, &account::amount_args(1, 0)));
    assert_eq!((r.status, r.version), (Status::VersionConflict as u16, 2));
    let r = call(&mut s, frame(1, 4, OP_DEPOSIT, 1, ids[0], 0, &[0; 32]));
    assert_eq!(r.status, Status::BadArgs as u16);
    let r = call(&mut s, frame(9, 0, 0, 1, ids[0], 0, &[]));
    assert_eq!(r.status, Status::BadArgs as u16);
    let r = call(&mut s, frame(3, 0, 0, 1, ids[1], 0, &[]));
    assert_eq!((r.status, r.app_code), (Status::App as u16, account::APP_NOT_EMPTY));
    let r = call(&mut s, frame(1, 0, OP_WITHDRAW, 1, ids[0], 0, &account::amount_args(101, 0)));
    assert_eq!(r.status, 0);
    let r = call(&mut s, frame(3, 0, 0, 1, ids[0], 0, &[]));
    assert_eq!((r.status, r.version, r.flags & 1), (0, 4, 1));
    assert_eq!(balance(&mut s, ids[0]), None);

    let mut bad = srv.connect();
    bad.write_all(&47u32.to_le_bytes()).unwrap();
    assert_eq!(bad.read(&mut [0u8; 1]).unwrap(), 0, "a short frame closes the connection");
    assert_eq!(balance(&mut s, ids[2]), Some(103));

    drop(srv);
    let srv = Server::start(&dir);
    let mut s = srv.connect();
    assert_eq!(balance(&mut s, ids[0]), None);
    for (i, id) in ids.iter().enumerate().skip(1) {
        assert_eq!(balance(&mut s, *id), Some(101 + i as i64));
    }
}

#[test]
fn a_half_closed_client_still_gets_every_reply() {
    let dir = TestDir::new("halfclose");
    let srv = Server::start(&dir);
    let mut s = srv.connect();
    let n = 100u64;
    let mut out = Vec::new();
    for i in 0..n {
        out.extend(frame(2, 0, TYPE_ID, i, ObjectId::NULL, 0, &account::create_args(1, i, b"a@b", b"n")));
    }
    s.write_all(&out).unwrap();
    s.shutdown(std::net::Shutdown::Write).unwrap();
    for i in 0..n {
        let r = read_resp(&mut s);
        assert_eq!((r.status, r.req_id, r.flags & 1), (0, i, 1));
    }
    assert_eq!(s.read(&mut [0u8; 1]).unwrap(), 0);
}
