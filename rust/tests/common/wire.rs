//! A client of a server on this machine.

use std::io::{Read, Write};
use std::net::TcpStream;

use snc_core::ObjectId;

pub fn frame(kind: u8, flags: u8, op: u32, req_id: u64, target: ObjectId, expected: u64, args: &[u8]) -> Vec<u8> {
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
pub struct Resp {
    pub flags: u8,
    pub status: u16,
    pub app_code: u16,
    pub req_id: u64,
    pub id: ObjectId,
    pub version: u64,
    pub body: Vec<u8>,
}

pub fn read_resp(s: &mut TcpStream) -> Resp {
    try_resp(s).unwrap()
}

/// An error: the connection ended first.
pub fn try_resp(s: &mut TcpStream) -> std::io::Result<Resp> {
    let mut h = [0u8; 48];
    s.read_exact(&mut h)?;
    let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    assert_eq!(h[4], 16);
    let mut body = vec![0u8; len - 48];
    s.read_exact(&mut body)?;
    let u16_at = |i: usize| u16::from_le_bytes(h[i..i + 2].try_into().unwrap());
    let u64_at = |i: usize| u64::from_le_bytes(h[i..i + 8].try_into().unwrap());
    assert_eq!(u32::from_le_bytes(h[12..16].try_into().unwrap()), 1);
    Ok(Resp {
        flags: h[5],
        status: u16_at(6),
        app_code: u16_at(8),
        req_id: u64_at(16),
        id: ObjectId::from_bytes(&h[24..40]),
        version: u64_at(40),
        body,
    })
}

pub fn call(s: &mut TcpStream, f: Vec<u8>) -> Resp {
    s.write_all(&f).unwrap();
    read_resp(s)
}

pub fn ask(admin: u16, line: &str) -> String {
    let mut c = TcpStream::connect(("127.0.0.1", admin)).unwrap();
    c.write_all(format!("{line}\n").as_bytes()).unwrap();
    let mut said = String::new();
    c.read_to_string(&mut said).unwrap();
    said
}
