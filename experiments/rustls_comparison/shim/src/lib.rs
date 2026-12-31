// Throwaway: rustls behind the C++ tls.h, to compare it with OpenSSL in the same engine (RB-6).
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{Resumption, WebPkiServerVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{ClientHello, ParsedCertificate, ResolvesServerCert, WebPkiClientVerifier};
use rustls::sign::CertifiedKey;
use rustls::*;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(feature = "aws")]
use rustls::crypto::aws_lc_rs as prov;
#[cfg(feature = "ring")]
use rustls::crypto::ring as prov;

struct G { roots: Arc<RootCertStore>, key: Arc<CertifiedKey>, cluster: String, p: Arc<CryptoProvider> }
static G: OnceLock<G> = OnceLock::new();

fn name_ok(s: &str, dots: bool) -> bool {
    (1..=63).contains(&s.len())
        && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || (dots && (c == b'.' || c == b'_')))
}

fn identity(der: &CertificateDer) -> Result<(String, c_uint, String), String> {
    let pc = webpki_cert(der)?;
    let uris: Vec<String> = pc;
    if uris.len() != 1 { return Err(format!("the certificate has {} URI names, not one", uris.len())); }
    let u = &uris[0];
    let rest = u.strip_prefix("snc://").ok_or(format!("URI name {u} is not snc://"))?;
    let v: Vec<&str> = rest.split('/').collect();
    let role = match v.get(1) { Some(&"member") => 1, Some(&"operator") => 2, Some(&"client") => 4, _ => 0 };
    if v.len() != 3 || !name_ok(v[0], false) || !name_ok(v[2], true) || role == 0 { return Err(format!("malformed URI name {u}")); }
    Ok((v[0].into(), role, v[2].into()))
}

fn webpki_cert(der: &CertificateDer) -> Result<Vec<String>, String> {
    let c = webpki::EndEntityCert::try_from(der).map_err(|e| format!("{e:?}"))?;
    Ok(c.valid_uri_names().map(|s| s.to_string()).collect())
}

type Learned = Arc<Mutex<(String, Option<(c_uint, String)>)>>;

#[derive(Debug)]
struct Check { server: bool, roles: c_uint, name: String, alpn: Vec<u8>, l: Learned, inner_c: Option<Arc<dyn ClientCertVerifier>>, p: Arc<CryptoProvider>, key: Arc<CertifiedKey> }

impl Check {
    fn who(&self, der: &CertificateDer) -> Result<(), Error> {
        let r = identity(der).and_then(|(cl, role, name)| {
            let g = G.get().unwrap();
            let rn = ["", "member", "operator", "", "client"][role as usize];
            if cl != g.cluster { return Err(format!("cluster {cl}, not {}", g.cluster)); }
            if self.server && role & self.roles == 0 { return Err(format!("{rn} {name} may not use this port")); }
            if !self.server && role != 1 { return Err(format!("the server is {rn} {name}, not a member")); }
            if !self.server && !self.name.is_empty() && name != self.name { return Err(format!("the server is {name}, not {}", self.name)); }
            Ok((role, name))
        });
        let mut l = self.l.lock().unwrap();
        match r {
            Ok(p) => { l.1 = Some(p); Ok(()) }
            Err(w) => { l.0 = w; Err(Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)) }
        }
    }
    fn note(&self, e: Error) -> Error { self.l.lock().unwrap().0 = e.to_string(); e }
}

impl ServerCertVerifier for Check {
    fn verify_server_cert(&self, ee: &CertificateDer, im: &[CertificateDer], _: &ServerName, _: &[u8], now: UnixTime) -> Result<ServerCertVerified, Error> {
        let c = ParsedCertificate::try_from(ee)?;
        rustls::client::verify_server_cert_signed_by_trust_anchor(&c, &G.get().unwrap().roots, im, now, self.p.signature_verification_algorithms.all).map_err(|e| self.note(e))?;
        self.who(ee)?;
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> { Err(Error::General("TLS 1.2".into())) }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> { crypto::verify_tls13_signature(m, c, d, &self.p.signature_verification_algorithms) }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> { self.p.signature_verification_algorithms.supported_schemes() }
}

impl ClientCertVerifier for Check {
    fn root_hint_subjects(&self) -> &[DistinguishedName] { &[] }
    fn verify_client_cert(&self, ee: &CertificateDer, im: &[CertificateDer], now: UnixTime) -> Result<ClientCertVerified, Error> {
        let v = self.inner_c.as_ref().unwrap().verify_client_cert(ee, im, now).map_err(|e| self.note(e))?;
        self.who(ee)?;
        Ok(v)
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> { Err(Error::General("TLS 1.2".into())) }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> { crypto::verify_tls13_signature(m, c, d, &self.p.signature_verification_algorithms) }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> { self.p.signature_verification_algorithms.supported_schemes() }
}

impl ResolvesServerCert for Check {
    fn resolve(&self, h: ClientHello) -> Option<Arc<CertifiedKey>> {
        let Some(mut a) = h.alpn() else { self.l.lock().unwrap().0 = "no ALPN".into(); return None };
        if !a.any(|x| x == self.alpn) { self.l.lock().unwrap().0 = format!("not {}", String::from_utf8_lossy(&self.alpn)); return None }
        Some(self.key.clone())
    }
}

#[derive(Debug)]
struct MyCert(Arc<CertifiedKey>);
impl rustls::client::ResolvesClientCert for MyCert {
    fn resolve(&self, _: &[&[u8]], _: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> { Some(self.0.clone()) }
    fn has_certs(&self) -> bool { true }
}

pub struct C { t: Connection, l: Learned, alpn: Vec<u8>, inb: Vec<u8>, at: usize, end: usize, out: Vec<u8>, off: usize, tls: bool }

fn s(p: *const c_char) -> String { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }

#[unsafe(no_mangle)]
pub extern "C" fn rtls_init(ca: *const c_char, cert: *const c_char, key: *const c_char, cluster: *const c_char) -> c_int {
    let f = || -> Result<G, Box<dyn std::error::Error>> {
        let mut r = RootCertStore::empty();
        for c in CertificateDer::pem_file_iter(s(ca))? { r.add(c?)?; }
        let chain = CertificateDer::pem_file_iter(s(cert))?.collect::<Result<Vec<_>, _>>()?;
        let p = Arc::new(prov::default_provider());
        let k = p.key_provider.load_private_key(PrivateKeyDer::from_pem_file(s(key))?)?;
        Ok(G { roots: Arc::new(r), key: Arc::new(CertifiedKey::new(chain, k)), cluster: s(cluster), p })
    };
    match f() { Ok(g) => { let _ = G.set(g); 0 } Err(e) => { eprintln!("rtls: {e}"); -1 } }
}

#[unsafe(no_mangle)]
pub extern "C" fn rtls_new(server: c_int, alpn: *const c_char, roles: c_uint, name: *const c_char) -> *mut C {
    let g = G.get().unwrap();
    let l: Learned = Default::default();
    let alpn = s(alpn).into_bytes();
    let mk = |inner| Arc::new(Check { server: server != 0, roles, name: s(name), alpn: alpn.clone(), l: l.clone(), inner_c: inner, p: g.p.clone(), key: g.key.clone() });
    let t = if server != 0 {
        let c = mk(Some(WebPkiClientVerifier::builder_with_provider(g.roots.clone(), g.p.clone()).build().unwrap()));
        let mut cfg = ServerConfig::builder_with_provider(g.p.clone()).with_protocol_versions(&[&version::TLS13]).unwrap()
            .with_client_cert_verifier(c.clone()).with_cert_resolver(c);
        cfg.alpn_protocols = vec![alpn.clone()];
        cfg.send_tls13_tickets = 0;
        cfg.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        Connection::Server(ServerConnection::new(Arc::new(cfg)).unwrap())
    } else {
        let mut cfg = ClientConfig::builder_with_provider(g.p.clone()).with_protocol_versions(&[&version::TLS13]).unwrap()
            .dangerous().with_custom_certificate_verifier(mk(None)).with_client_cert_resolver(Arc::new(MyCert(g.key.clone())));
        cfg.alpn_protocols = vec![alpn.clone()];
        cfg.resumption = Resumption::disabled();
        cfg.enable_sni = false;
        Connection::Client(ClientConnection::new(Arc::new(cfg), ServerName::try_from("snc").unwrap()).unwrap())
    };
    let mut t = t;
    t.set_buffer_limit(None);
    Box::into_raw(Box::new(C { t, l, alpn, inb: vec![0; 5 + (1 << 16)], at: 0, end: 0, out: vec![], off: 0, tls: false }))
}

impl C {
    // 1 progress, 0 end of stream, -1 errno, -2 TLS error
    fn feed(&mut self, fd: c_int) -> c_int {
        // One record at a time, as OpenSSL reads: what is left stays in the socket, where the caller's poll sees it.
        if self.at == self.end && self.at != 0 { (self.at, self.end) = (0, 0); }
        while self.at == 0 {
            let need = if self.end < 5 { 5 } else { 5 + u16::from_be_bytes([self.inb[3], self.inb[4]]) as usize };
            if self.end == need || need > self.inb.len() { break; }
            let n = unsafe { libc::read(fd, self.inb[self.end..].as_mut_ptr().cast(), need - self.end) };
            if n <= 0 { return n as c_int; }
            self.end += n as usize;
        }
        self.tls |= self.inb[0] == 22;
        while self.at < self.end && self.t.wants_read() {
            match self.t.read_tls(&mut &self.inb[self.at..self.end]) {
                Ok(n) if n > 0 => self.at += n,
                _ => return -2,
            }
            if let Err(e) = self.t.process_new_packets() {
                let mut l = self.l.lock().unwrap();
                if l.0.is_empty() { l.0 = e.to_string(); }
                return -2;
            }
        }
        1
    }
    fn flush(&mut self, fd: c_int, flags: c_int) -> c_int {
        while self.t.wants_write() { let _ = self.t.write_tls(&mut self.out); }
        while self.off < self.out.len() {
            let n = unsafe { libc::send(fd, self.out[self.off..].as_ptr().cast(), self.out.len() - self.off, flags | libc::MSG_NOSIGNAL) };
            if n < 0 {
                return match io::Error::last_os_error().raw_os_error() { Some(libc::EINTR) => continue, Some(libc::EAGAIN) => 0, _ => -1 };
            }
            self.off += n as usize;
        }
        self.out.clear();
        self.off = 0;
        0
    }
    fn owes(&self) -> bool { self.off < self.out.len() || self.t.wants_write() }
}

fn why(c: &C, w: &str) { let mut l = c.l.lock().unwrap(); if l.0.is_empty() { l.0 = w.into(); } }

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_step(c: *mut C, fd: c_int, want: *mut i16) -> c_int {
    let c = unsafe { &mut *c };
    loop {
        if c.flush(fd, 0) < 0 { why(c, "connection closed"); return -1; }
        if c.owes() { unsafe { *want = libc::POLLOUT }; return 0; }
        if !c.t.is_handshaking() {
            if c.t.alpn_protocol() != Some(&c.alpn) { why(c, &format!("the server did not select {}", String::from_utf8_lossy(&c.alpn))); return -1; }
            return 1;
        }
        match c.feed(fd) {
            1 => {}
            0 => { why(c, "connection closed"); return -1; }
            -1 if io::Error::last_os_error().raw_os_error() == Some(libc::EAGAIN) => { unsafe { *want = libc::POLLIN }; return 0; }
            -1 => { why(c, "connection closed"); return -1; }
            // Not TLS at all: no alert, as OpenSSL.
            _ => { if c.tls { c.flush(fd, 0); } return -1; }
        }
    }
}

fn give(v: &[u8], b: *mut c_void, n: usize) -> c_int { if v.len() <= n { unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), b.cast(), v.len()) }; } v.len() as c_int }

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_why(c: *const C, b: *mut c_void, n: usize) -> c_int { let v = unsafe { &*c }.l.lock().unwrap().0.clone(); give(&v.as_bytes()[..v.len().min(n)], b, n) }
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_peer(c: *const C, role: *mut c_uint, b: *mut c_void, n: usize) -> c_int {
    let l = unsafe { &*c }.l.lock().unwrap();
    let Some((r, name)) = &l.1 else { return 0 };
    unsafe { *role = *r };
    give(name.as_bytes(), b, n)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_der(c: *const C, b: *mut c_void, n: usize) -> c_int { unsafe { &*c }.t.peer_certificates().and_then(|v| v.first()).map_or(0, |d| give(d, b, n)) }

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_recv(c: *mut C, fd: c_int, b: *mut u8, n: usize) -> isize {
    let c = unsafe { &mut *c };
    let b = unsafe { std::slice::from_raw_parts_mut(b, n) };
    if c.owes() { c.flush(fd, libc::MSG_DONTWAIT); }
    if n == 0 { return 0; }
    let mut got = 0;
    loop {
        match c.t.reader().read(&mut b[got..]) {
            Ok(0) => return got as isize,
            Ok(k) => { got += k; if got == n || c.at == c.end { return got as isize; } }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => { if got > 0 && c.at == c.end { return got as isize; } }
            Err(_) => return got as isize,
        }
        match c.feed(fd) { 1 => {} 0 => return 0, -1 => return -1, _ => { unsafe { *libc::__errno_location() = libc::ECONNRESET }; return -1 } }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_send(c: *mut C, fd: c_int, b: *const u8, n: usize, flags: c_int) -> isize {
    let c = unsafe { &mut *c };
    if c.flush(fd, flags) < 0 { return -1; }
    if c.owes() { unsafe { *libc::__errno_location() = libc::EAGAIN }; return -1; }
    if n == 0 { return 0; }
    let m = n.min(64 << 10);
    if c.t.writer().write_all(unsafe { std::slice::from_raw_parts(b, m) }).is_err() { unsafe { *libc::__errno_location() = libc::EPIPE }; return -1; }
    if c.flush(fd, flags) < 0 { return -1; }
    m as isize
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_pending(c: *const C) -> c_int { unsafe { &*c }.owes() as c_int }
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_flush(c: *mut C, fd: c_int, flags: c_int) -> c_int { unsafe { &mut *c }.flush(fd, flags) }
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rtls_free(c: *mut C) { drop(unsafe { Box::from_raw(c) }) }
#[unsafe(no_mangle)]
pub extern "C" fn rtls_provider() -> *const c_char { if cfg!(feature = "aws") { c"rustls 0.23.49 aws-lc-rs".as_ptr() } else { c"rustls 0.23.49 ring".as_ptr() } }
#[allow(unused)] type _U = WebPkiServerVerifier;
