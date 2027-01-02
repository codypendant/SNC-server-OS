//! TLS 1.3 with certificates on both ends (docs/PORT_AUTHENTICATION_DESIGN.md), as src/net/tls.cpp has it with OpenSSL.
//! A certificate names its owner `snc://CLUSTER/ROLE/NAME`. Without `--tls-dir` every channel is plain and on loopback.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, ToSocketAddrs};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{ResolvesClientCert, Resumption, verify_server_cert_signed_by_trust_anchor};
use rustls::crypto::{CryptoProvider, aws_lc_rs, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{
    ClientHello, NoServerSessionStorage, ParsedCertificate, ResolvesServerCert, WebPkiClientVerifier,
};
use rustls::sign::CertifiedKey;
use rustls::version::TLS13;
use rustls::{
    CertificateError, ClientConfig, ClientConnection, Connection, DigitallySignedStruct, DistinguishedName, Error,
    RootCertStore, ServerConfig, ServerConnection, SignatureScheme,
};

use crate::conn::Waker;
use crate::sys::{EPOLLIN, EPOLLONESHOT, EPOLLOUT, Epoll, deaf, pin_to};
use crate::wal::strerror;

pub const LIBRARY: &str = "rustls 0.23.49, provider: aws-lc-rs";

pub const MEMBER: u8 = 1;
pub const OPERATOR: u8 = 2;
pub const CLIENT: u8 = 4;

/// What a connection is for; each port takes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chan {
    Repl,
    Seed,
    Link,
    Witness,
    Admin,
    Client,
}

impl Chan {
    fn protocol(self) -> &'static str {
        match self {
            Chan::Repl => "snc-repl/3",
            Chan::Seed => "snc-seed/1",
            Chan::Link => "snc-link/1",
            Chan::Witness => "snc-witness/1",
            Chan::Admin => "snc-admin/1",
            Chan::Client => "snc-client/1",
        }
    }
}

/// Who is at the other end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peer {
    pub role: u8,
    pub name: String,
}

struct Tls {
    provider: Arc<CryptoProvider>,
    roots: Arc<RootCertStore>,
    clients: Arc<dyn ClientCertVerifier>,
    key: Arc<CertifiedKey>,
    cluster: String,
    name: String,
    /// When its certificate expires, in seconds since the epoch.
    until: i64,
    hands: Sender<Hand>,
    wake: Waker,
}

static TLS: OnceLock<Tls> = OnceLock::new();

pub fn on() -> bool {
    TLS.get().is_some()
}

fn tls() -> &'static Tls {
    TLS.get().expect("--tls-dir")
}

pub fn own_name() -> &'static str {
    &tls().name
}

/// Without TLS a node reaches only its own machine.
pub fn may_dial(ip: Ipv4Addr) -> bool {
    on() || ip.is_loopback()
}

fn now_s() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// How many whole days this process's certificate is still valid.
pub fn cert_days() -> i64 {
    TLS.get().map_or(-1, |t| (t.until - now_s()) / 86_400)
}

fn plain_name(s: &str, more: &[u8]) -> bool {
    let ok = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || more.contains(&c);
    (1..=63).contains(&s.len()) && s.bytes().all(ok)
}

pub fn valid_name(s: &str) -> bool {
    plain_name(s, b"._")
}

fn role_name(role: u8) -> &'static str {
    match role {
        MEMBER => "member",
        OPERATOR => "operator",
        _ => "client",
    }
}

/// The certificate's one URI name, `snc://CLUSTER/ROLE/NAME`.
fn identity(cert: &CertificateDer) -> Result<(String, Peer), String> {
    let cert = webpki::EndEntityCert::try_from(cert).map_err(|e| e.to_string())?;
    let mut all = cert.valid_uri_names();
    let (Some(uri), None) = (all.next(), all.next()) else {
        return Err(format!("the certificate has {} URI names, not one", cert.valid_uri_names().count()));
    };
    let rest = uri.strip_prefix("snc://").ok_or_else(|| format!("URI name {uri} is not snc://"))?;
    let role = |r| match r {
        "member" => MEMBER,
        "operator" => OPERATOR,
        "client" => CLIENT,
        _ => 0,
    };
    match rest.split('/').collect::<Vec<_>>()[..] {
        [cluster, r, name] if role(r) != 0 && plain_name(cluster, b"") && valid_name(name) => {
            Ok((cluster.into(), Peer { role: role(r), name: name.into() }))
        }
        _ => Err(format!("malformed URI name {uri}")),
    }
}

/// One DER element: its tag, what it holds, and what follows it.
fn element(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&[tag, first], rest) = b.split_first_chunk()?;
    let (len, rest) = match first {
        0..=0x7f => (usize::from(first), rest),
        0x81..=0x84 => {
            let (n, rest) = rest.split_at_checked(usize::from(first & 0x7f))?;
            (n.iter().fold(0, |v, &b| v << 8 | usize::from(b)), rest)
        }
        _ => return None,
    };
    let (held, rest) = rest.split_at_checked(len)?;
    Some((tag, held, rest))
}

/// From when to when a certificate is valid, in seconds since the epoch.
fn validity(cert: &[u8]) -> Option<(i64, i64)> {
    let (_, signed, _) = element(element(cert)?.1)?;
    let mut rest = signed;
    if signed.first() == Some(&0xa0) {
        rest = element(rest)?.2; // the version
    }
    for _ in 0..3 {
        rest = element(rest)?.2; // the number, the algorithm, the issuer
    }
    let (_, both, _) = element(rest)?;
    let (tag, from, rest) = element(both)?;
    let (tag2, to, _) = element(rest)?;
    Some((time(tag, from)?, time(tag2, to)?))
}

/// UTCTime `YYMMDDHHMMSSZ` or GeneralizedTime `YYYYMMDDHHMMSSZ`.
fn time(tag: u8, b: &[u8]) -> Option<i64> {
    let digits: Vec<i64> = b.strip_suffix(b"Z")?.iter().map(|c| i64::from(c.wrapping_sub(b'0'))).collect();
    let two: Vec<i64> = digits.chunks(2).map(|p| p.iter().fold(0, |v, d| v * 10 + d)).collect();
    let (year, rest) = match (tag, &two[..]) {
        (0x17, [y, rest @ ..]) => (if *y < 50 { 2000 + y } else { 1900 + y }, rest),
        (0x18, [c, y, rest @ ..]) => (c * 100 + y, rest),
        _ => return None,
    };
    let &[month, day, h, m, s] = rest else { return None };
    // Days from the civil date (H. Hinnant), with years that begin in March.
    let y = if month <= 2 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + of_year - 719_468;
    digits.iter().all(|d| (0..10).contains(d)).then_some(((days * 24 + h) * 60 + m) * 60 + s)
}

/// The TLS library has one: no other is needed for the operator's tools.
pub fn sha256(data: &[u8]) -> Vec<u8> {
    let suite = aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256.tls13().expect("its name says so");
    suite.common.hash_provider.hash(data).as_ref().to_vec()
}

/// TLS for this process, from DIR/ca.pem, cert.pem and key.pem, whose owner must have one of the roles `own`. `cpus`: where
/// the handshakes run.
pub fn init(dir: &Path, cluster: &str, own: u8, cpus: Vec<usize>) -> Result<(), String> {
    if !plain_name(cluster, b"") {
        return Err("--cluster-name must be 1-63 of a-z, 0-9, -".into());
    }
    let at = |f: &str| format!("{}/{f}", dir.display());
    let (ca, cert, key) = (at("ca.pem"), at("cert.pem"), at("key.pem"));
    for f in [&ca, &cert, &key] {
        fs::File::open(f).map_err(|e| format!("{f}: {}", strerror(&e)))?;
    }
    if fs::metadata(&key).map_or(true, |m| m.permissions().mode() & 0o77 != 0) {
        return Err(format!("{key}: readable by group or others (chmod 600)"));
    }
    let read = |f: &str, what| -> Result<Vec<CertificateDer>, String> {
        let all = CertificateDer::pem_file_iter(f).and_then(|i| i.collect::<Result<Vec<_>, _>>());
        all.ok().filter(|v| !v.is_empty()).ok_or_else(|| format!("{f}: not a {what}"))
    };
    let provider = Arc::new(aws_lc_rs::default_provider());
    let chain = read(&cert, "certificate")?;
    let private = PrivateKeyDer::from_pem_file(&key).ok();
    let private = private.and_then(|k| provider.key_provider.load_private_key(k).ok());
    let certified = CertifiedKey::new(chain, private.ok_or_else(|| format!("{key}: not a key"))?);
    if certified.keys_match().is_err() {
        return Err(format!("{key}: does not match {cert}"));
    }
    let mut roots = RootCertStore::empty();
    for c in read(&ca, "CA certificate")? {
        roots.add(c).map_err(|_| format!("{ca}: not a CA certificate"))?;
    }
    let (roots, certified) = (Arc::new(roots), Arc::new(certified));
    let mine = &certified.cert[0];
    let (from, until) = validity(mine).ok_or_else(|| format!("{cert}: not a certificate"))?;
    if from > now_s() || until <= now_s() {
        return Err(format!("{cert}: {}", if from > now_s() { "is not valid yet" } else { "has expired" }));
    }
    let (its, me) = identity(mine).map_err(|why| format!("{cert}: {why}"))?;
    if its != cluster {
        return Err(format!("{cert}: names cluster {its}, not --cluster-name {cluster}"));
    }
    if me.role & own == 0 {
        return Err(format!("{cert}: a {} certificate, not one this program uses", role_name(me.role)));
    }
    let clients = WebPkiClientVerifier::builder_with_provider(roots.clone(), provider.clone()).build();
    let clients = clients.map_err(|e| format!("{ca}: {e}"))?;
    let (hands, given) = channel();
    let wake = Waker::new().map_err(|e| format!("eventfd: {}", strerror(&e)))?;
    let t = Tls {
        provider,
        roots,
        clients,
        key: certified.clone(),
        cluster: cluster.into(),
        name: me.name,
        until,
        hands,
        wake: wake.clone(),
    };
    signed(&t, mine, &certified.cert[1..], UnixTime::now()).map_err(|e| format!("{cert}: {e} against {ca}"))?;
    assert!(TLS.set(t).is_ok(), "once");
    let handshakes = move || {
        let _ = pin_to(&cpus);
        shake_all(given, wake)
    };
    let named = |name: &str| thread::Builder::new().name(name.into());
    let expiry = || {
        loop {
            let days = cert_days();
            if days <= 30 {
                eprintln!("snc: TLS: this process's certificate expires in {days} days");
            }
            thread::sleep(Duration::from_secs(86_400));
        }
    };
    let started = deaf(|| named("snc-tls").spawn(handshakes).and_then(|_| named("snc-tls-expiry").spawn(expiry)));
    started.map(drop).map_err(|e| format!("a thread: {}", strerror(&e)))
}

fn signed(t: &Tls, cert: &CertificateDer, more: &[CertificateDer], now: UnixTime) -> Result<(), Error> {
    let cert = ParsedCertificate::try_from(cert)?;
    verify_server_cert_signed_by_trust_anchor(
        &cert,
        &t.roots,
        more,
        now,
        t.provider.signature_verification_algorithms.all,
    )
}

/// What one handshake accepts.
#[derive(Debug)]
struct Check {
    chan: Chan,
    /// At a port: who may use it; 0: this end dials a member.
    roles: u8,
    /// Of the member; empty: any.
    name: String,
    /// Why it was refused, or by whom it was answered.
    found: Mutex<Result<Peer, String>>,
}

impl Check {
    fn new(chan: Chan, roles: u8, name: &str) -> Arc<Check> {
        Arc::new(Check { chan, roles, name: name.into(), found: Mutex::new(Err(String::new())) })
    }

    fn refuse(&self, why: String) -> Error {
        *self.found.lock().unwrap() = Err(why);
        Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)
    }

    fn who(&self, cert: &CertificateDer) -> Result<(), Error> {
        let (cluster, peer) = identity(cert).map_err(|why| self.refuse(why))?;
        let (role, name) = (role_name(peer.role), &peer.name);
        let why = match () {
            _ if cluster != tls().cluster => format!("cluster {cluster}, not {}", tls().cluster),
            _ if self.roles != 0 && peer.role & self.roles == 0 => format!("{role} {name} may not use this port"),
            _ if self.roles == 0 && peer.role != MEMBER => format!("the server is {role} {name}, not a member"),
            _ if self.roles == 0 && !self.name.is_empty() && *name != self.name => {
                format!("the server is {name}, not {}", self.name)
            }
            _ => {
                *self.found.lock().unwrap() = Ok(peer);
                return Ok(());
            }
        };
        Err(self.refuse(why))
    }

    fn signature(m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(m, c, d, &tls().provider.signature_verification_algorithms)
    }

    fn schemes() -> Vec<SignatureScheme> {
        tls().provider.signature_verification_algorithms.supported_schemes()
    }
}

const NOT_13: Error = Error::PeerIncompatible(rustls::PeerIncompatible::Tls13RequiredForQuic);

impl ServerCertVerifier for Check {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer,
        more: &[CertificateDer],
        _: &ServerName,
        _: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        signed(tls(), cert, more, now)?;
        self.who(cert).map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(NOT_13)
    }

    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Check::signature(m, c, d)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        Check::schemes()
    }
}

impl ClientCertVerifier for Check {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        cert: &CertificateDer,
        more: &[CertificateDer],
        now: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        let ok = tls().clients.verify_client_cert(cert, more, now)?;
        self.who(cert).map(|()| ok)
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(NOT_13)
    }

    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Check::signature(m, c, d)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        Check::schemes()
    }
}

impl ResolvesServerCert for Check {
    fn resolve(&self, hello: ClientHello) -> Option<Arc<CertifiedKey>> {
        let want = self.chan.protocol();
        let why = match hello.alpn().map(|mut all| all.any(|p| p == want.as_bytes())) {
            Some(true) => return Some(tls().key.clone()),
            Some(false) => format!("not {want}"),
            None => "no ALPN".into(),
        };
        self.refuse(why);
        None
    }
}

#[derive(Debug)]
struct Mine;

impl ResolvesClientCert for Mine {
    fn resolve(&self, _: &[&[u8]], _: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        Some(tls().key.clone())
    }

    fn has_certs(&self) -> bool {
        true
    }
}

/// The length of a TLS record's header, and what may follow it.
const HEAD: usize = 5;
const RECORD: usize = 16_384 + 256;
/// What one write takes.
const WRITE: usize = 64 << 10;

struct Layer {
    c: Connection,
    /// The record of the handshake that arrives. One at a time: what came behind the last one no poll would show.
    record: Box<[u8; HEAD + RECORD]>,
    have: usize,
    /// Decrypted, and not yet read.
    held: usize,
}

/// A connection to another node or a client, plain or not, in whatever mode its socket is.
pub struct Stream {
    s: Arc<TcpStream>,
    layer: Option<Box<Layer>>,
    by: Option<Instant>,
}

/// The socket, which waits no longer than until then.
#[derive(Clone, Copy)]
struct Socket<'a>(&'a TcpStream, Option<Instant>);

impl Socket<'_> {
    fn wait<T>(
        self,
        limit: fn(&TcpStream, Option<Duration>) -> io::Result<()>,
        act: impl FnOnce(&TcpStream) -> io::Result<T>,
    ) -> io::Result<T> {
        let Some(by) = self.1 else { return act(self.0) };
        let left = by.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        limit(self.0, Some(left))?;
        act(self.0).map_err(|e| if e.kind() == ErrorKind::WouldBlock { ErrorKind::TimedOut.into() } else { e })
    }
}

impl Read for Socket<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.wait(TcpStream::set_read_timeout, |mut s| s.read(buf))
    }
}

impl Write for Socket<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.wait(TcpStream::set_write_timeout, |mut s| s.write(buf))
    }

    fn write_vectored(&mut self, bufs: &[io::IoSlice]) -> io::Result<usize> {
        self.wait(TcpStream::set_write_timeout, |mut s| s.write_vectored(bufs))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl From<TcpStream> for Stream {
    fn from(s: TcpStream) -> Stream {
        Stream { s: Arc::new(s), layer: None, by: None }
    }
}

impl AsRawFd for Stream {
    fn as_raw_fd(&self) -> RawFd {
        self.s.as_raw_fd()
    }
}

impl Layer {
    /// Takes in what arrived, or, of a handshake, one more record. False: the other end is gone.
    fn take(&mut self, mut s: Socket) -> io::Result<bool> {
        if !self.c.is_handshaking() {
            return Ok(self.c.read_tls(&mut s)? != 0 && self.decrypt().map(|()| true)?);
        }
        loop {
            let want = match self.have {
                0..HEAD => HEAD,
                _ => HEAD + usize::from(u16::from_be_bytes([self.record[3], self.record[4]])),
            };
            if want > self.record.len() {
                return Err(io::Error::new(ErrorKind::InvalidData, "not TLS"));
            }
            if self.have == want {
                break;
            }
            match s.read(&mut self.record[self.have..want]) {
                Ok(0) => return Ok(false),
                Ok(n) => self.have += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        let record = std::mem::take(&mut self.have);
        let mut at = 0;
        while at < record {
            at += self.c.read_tls(&mut &self.record[at..record])?;
            self.decrypt()?;
        }
        Ok(true)
    }

    fn decrypt(&mut self) -> io::Result<()> {
        let now = self.c.process_new_packets().map_err(|e| io::Error::new(ErrorKind::InvalidData, e))?;
        self.held = now.plaintext_bytes_to_read();
        Ok(())
    }

    /// Sends what the socket takes.
    fn flush(&mut self, mut s: Socket) -> io::Result<()> {
        while self.c.wants_write() {
            match self.c.write_tls(&mut s) {
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

impl Stream {
    pub fn socket(&self) -> &Arc<TcpStream> {
        &self.s
    }

    /// Bytes that `write` took and the socket did not yet: `flush` when there is room.
    pub fn owes(&self) -> bool {
        self.layer.as_ref().is_some_and(|l| l.c.wants_write())
    }

    /// Bytes that no poll shows are there to read.
    pub fn holds(&self) -> bool {
        self.layer.as_ref().is_some_and(|l| l.held != 0)
    }

    /// Whether every certificate that the other end showed is valid now, and until when. Plain: always.
    pub fn valid(&self) -> Result<i64, String> {
        let Some(l) = &self.layer else { return Ok(i64::MAX) };
        let mut until = i64::MAX;
        for (i, cert) in l.c.peer_certificates().unwrap_or_default().iter().enumerate() {
            let whose = if i == 0 { "the peer certificate" } else { "a certificate in its chain" };
            let (from, to) = validity(cert).ok_or_else(|| format!("{whose} is unreadable"))?;
            if from > now_s() || to <= now_s() {
                return Err(format!("{whose} {}", if from > now_s() { "is not valid yet" } else { "has expired" }));
            }
            until = until.min(to);
        }
        Ok(until)
    }

    /// What `act` does here, on a blocking socket, over by then however slow the other end is: also within one record of
    /// TLS. Done too late is not done. Leaves the socket without timeouts.
    pub fn in_time<T>(&mut self, by: Instant, act: impl FnOnce(&mut Stream) -> io::Result<T>) -> io::Result<T> {
        self.by = Some(by);
        let done = act(self);
        self.by = None;
        self.s.set_read_timeout(None).and_then(|()| self.s.set_write_timeout(None))?;
        if done.is_ok() && Instant::now() >= by { Err(ErrorKind::TimedOut.into()) } else { done }
    }

    /// `read_exact`, that is over by then.
    pub fn read_exact_by(&mut self, buf: &mut [u8], by: Instant) -> io::Result<()> {
        self.in_time(by, |s| s.read_exact(buf))
    }

    /// A kept one closes after an hour, or 30 days before a certificate of the other end expires.
    pub fn kept_until(&self) -> SystemTime {
        let hour = SystemTime::now() + Duration::from_secs(3600);
        let until = self.valid().unwrap_or(0).saturating_sub(30 * 86_400).clamp(0, 1 << 40) as u64;
        hour.min(UNIX_EPOCH + Duration::from_secs(until))
    }

    /// Says why, if it must close.
    pub fn may_stay(&self, until: SystemTime, what: &str) -> bool {
        let why = match self.valid() {
            _ if SystemTime::now() >= until => "age cap".into(),
            Ok(_) => return true,
            Err(why) => format!("peer chain invalid: {why}"),
        };
        eprintln!("snc: kept connection {what} closed: {why}");
        false
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut s = Socket(&self.s, self.by);
        let Some(l) = &mut self.layer else { return s.read(buf) };
        l.flush(s)?;
        loop {
            match l.c.reader().read(buf) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                done => {
                    l.held -= *done.as_ref().unwrap_or(&0);
                    return done;
                }
            }
            if !l.take(s)? {
                return Ok(0);
            }
        }
    }
}

impl Write for Stream {
    /// It may take more than the socket: see `owes`.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut s = Socket(&self.s, self.by);
        let Some(l) = &mut self.layer else { return s.write(buf) };
        l.flush(s)?;
        if l.c.wants_write() {
            return Err(ErrorKind::WouldBlock.into());
        }
        let n = l.c.writer().write(&buf[..buf.len().min(WRITE)])?;
        l.flush(s)?;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        let Some(l) = &mut self.layer else { return Ok(()) };
        l.flush(Socket(&self.s, self.by))?;
        if l.c.wants_write() { Err(ErrorKind::WouldBlock.into()) } else { Ok(()) }
    }
}

/// A handshake under way.
struct Shake {
    s: Stream,
    check: Arc<Check>,
}

impl Shake {
    fn new(s: TcpStream, check: Arc<Check>) -> Result<Shake, String> {
        s.set_nonblocking(true).map_err(|e| strerror(&e))?;
        let t = tls();
        let protocols = vec![check.chan.protocol().into()];
        let mut c: Connection = if check.roles != 0 {
            let c = ServerConfig::builder_with_provider(t.provider.clone()).with_protocol_versions(&[&TLS13]);
            let c = c.map_err(|e| e.to_string())?;
            let mut c = c.with_client_cert_verifier(check.clone()).with_cert_resolver(check.clone());
            c.alpn_protocols = protocols;
            c.send_tls13_tickets = 0;
            c.session_storage = Arc::new(NoServerSessionStorage {});
            ServerConnection::new(Arc::new(c)).map_err(|e| e.to_string())?.into()
        } else {
            let c = ClientConfig::builder_with_provider(t.provider.clone()).with_protocol_versions(&[&TLS13]);
            let c = c.map_err(|e| e.to_string())?.dangerous().with_custom_certificate_verifier(check.clone());
            let mut c = c.with_client_cert_resolver(Arc::new(Mine));
            c.alpn_protocols = protocols;
            c.resumption = Resumption::disabled();
            c.enable_sni = false;
            let whom = ServerName::try_from("snc").expect("a name");
            ClientConnection::new(Arc::new(c), whom).map_err(|e| e.to_string())?.into()
        };
        c.set_buffer_limit(None);
        let layer = Layer { c, record: Box::new([0; HEAD + RECORD]), have: 0, held: 0 };
        Ok(Shake { s: Stream { s: Arc::new(s), layer: Some(Box::new(layer)), by: None }, check })
    }

    /// What it waits for; None: it is done.
    fn step(&mut self) -> Result<Option<u32>, String> {
        let (s, l) = (Socket(&self.s.s, None), self.s.layer.as_mut().expect("a handshake"));
        let closed = |e: io::Error| match e.kind() {
            ErrorKind::InvalidData => e.to_string(),
            _ => "connection closed".into(),
        };
        let why = loop {
            if let Err(e) = l.flush(s) {
                break closed(e);
            }
            if l.c.wants_write() {
                return Ok(Some(EPOLLOUT));
            }
            if !l.c.is_handshaking() {
                match l.c.alpn_protocol() {
                    Some(p) if p == self.check.chan.protocol().as_bytes() => return Ok(None),
                    _ => break format!("the server did not select {}", self.check.chan.protocol()),
                }
            }
            match l.take(s) {
                Ok(true) => {}
                Ok(false) => break "connection closed".into(),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(Some(EPOLLIN)),
                Err(e) => {
                    // To what is no TLS at all it says nothing, as OpenSSL does.
                    if l.record[0] == 22 || l.record[0] == 23 {
                        let _ = l.flush(s);
                    }
                    break closed(e);
                }
            }
        };
        let found = self.check.found.lock().unwrap().clone();
        Err(found.err().filter(|w| !w.is_empty()).unwrap_or(why))
    }

    fn done(self) -> (Stream, Peer) {
        let peer = self.check.found.lock().unwrap().clone();
        (self.s, peer.expect("a name"))
    }
}

/// Makes a dialed connection one with that member, by then; not on a shard's thread. Plain without TLS.
pub fn connect(s: TcpStream, chan: Chan, name: &str, by: Instant) -> Result<Stream, String> {
    if !on() {
        return Ok(s.into());
    }
    let mut shake = Shake::new(s, Check::new(chan, 0, name))?;
    let epoll = Epoll::new().and_then(|e| e.add(shake.s.as_raw_fd(), 0, 0).map(|()| e)).map_err(|e| strerror(&e))?;
    while let Some(want) = shake.step()? {
        let left = by.saturating_duration_since(Instant::now());
        epoll.modify(shake.s.as_raw_fd(), want, 0).map_err(|e| strerror(&e))?;
        if left.is_zero() || epoll.wait(Some(left)).map_err(|e| strerror(&e))?.is_empty() && Instant::now() >= by {
            return Err("handshake deadline".into());
        }
    }
    shake.s.s.set_nonblocking(false).map_err(|e| strerror(&e))?;
    Ok(shake.done().0)
}

/// An accepted connection on its way through the handshake thread. Dropped, it ends.
pub struct Shaking(Arc<Job>);

struct Job {
    /// It sent something.
    heard: AtomicBool,
    dropped: AtomicBool,
    ended: Mutex<Option<Result<(Stream, Peer), String>>>,
    bell: Waker,
}

impl Shaking {
    /// `bell` rings once it ended.
    pub fn new(s: TcpStream, chan: Chan, roles: u8, bell: &Waker) -> Shaking {
        let (heard, dropped, ended) = (AtomicBool::new(false), AtomicBool::new(false), Mutex::new(None));
        let job = Arc::new(Job { heard, dropped, ended, bell: bell.clone() });
        let new = Some((s, Check::new(chan, roles, "")));
        let _ = tls().hands.send(Hand { job: job.clone(), new, shake: None, by: Instant::now() + SHAKE });
        tls().wake.wake();
        Shaking(job)
    }

    pub fn heard(&self) -> bool {
        self.0.heard.load(Relaxed)
    }

    /// The connection and who is there, or why not, once.
    pub fn ended(&self) -> Option<Result<(Stream, Peer), String>> {
        self.0.ended.lock().unwrap().take()
    }
}

impl Drop for Shaking {
    fn drop(&mut self) {
        self.0.dropped.store(true, Relaxed);
        tls().wake.wake();
    }
}

struct Hand {
    job: Arc<Job>,
    /// It has sent nothing yet, and costs nothing until it does.
    new: Option<(TcpStream, Arc<Check>)>,
    shake: Option<Shake>,
    by: Instant,
}

impl Hand {
    /// What it waits for, or `None` when it is done.
    fn step(&mut self) -> Result<Option<u32>, String> {
        self.job.heard.store(true, Relaxed);
        if let Some((s, check)) = self.new.take() {
            self.shake = Some(Shake::new(s, check)?);
        }
        self.shake.as_mut().unwrap().step()
    }
}

/// The thread that makes every port's handshakes, so that no shard waits for a stranger's.
fn shake_all(given: Receiver<Hand>, wake: Waker) {
    const WAKE: u64 = u64::MAX;
    let epoll = Epoll::new().expect("epoll_create1");
    epoll.add(wake.fd(), EPOLLIN, WAKE).expect("epoll_ctl");
    let (mut all, mut next) = (HashMap::new(), 0u64);
    loop {
        let first = all.values().map(|h: &Hand| h.by).min();
        let events = epoll.wait(first.map(|t| t.saturating_duration_since(Instant::now()))).expect("epoll_wait");
        wake.clear();
        for h in given.try_iter() {
            // Its descriptor goes with it, and that takes it out of the poll.
            if !h.job.dropped.load(Relaxed)
                && epoll.add(h.new.as_ref().unwrap().0.as_raw_fd(), EPOLLIN | EPOLLONESHOT, next).is_ok()
            {
                all.insert(next, h);
                next += 1;
            }
        }
        for (key, _) in events {
            let Some(mut h) = all.remove(&key) else { continue };
            let ended = match h.step() {
                Ok(Some(want)) => {
                    let fd = h.shake.as_ref().unwrap().s.as_raw_fd();
                    epoll.modify(fd, want | EPOLLONESHOT, key).expect("epoll_ctl");
                    all.insert(key, h);
                    continue;
                }
                Ok(None) => Ok(h.shake.take().unwrap()),
                Err(why) => Err(why),
            };
            let gone = |h: Shake| epoll.delete(h.s.as_raw_fd()).map(|()| h.done()).map_err(|e| strerror(&e));
            *h.job.ended.lock().unwrap() = Some(ended.and_then(gone));
            h.job.bell.wake();
        }
        let now = Instant::now();
        all.retain(|_, h| {
            let late = now >= h.by;
            if late {
                *h.job.ended.lock().unwrap() = Some(Err("handshake deadline".into()));
                h.job.bell.wake();
            }
            !late && !h.job.dropped.load(Relaxed)
        });
    }
}

/// A connection that a port took, and who it is from.
pub struct Accepted {
    pub s: Stream,
    pub from: Ipv4Addr,
    pub peer: Peer,
}

struct Pending {
    shaking: Shaking,
    from: Ipv4Addr,
    known: bool,
}

/// The connections of a port until their handshakes end, each for a second at most: a few from addresses that this node
/// is configured with, so that strangers cannot crowd them out, and more from others, a few from each.
pub struct Acceptor {
    port: &'static str,
    chan: Chan,
    roles: u8,
    pending: Vec<Pending>,
    ready: VecDeque<Accepted>,
    bell: Waker,
}

const KNOWN: usize = 4;
const STRANGERS: usize = 64;
const PER_SOURCE: usize = 4;
/// How long a handshake may take.
pub const SHAKE: Duration = Duration::from_secs(1);

/// Whom a full set of pending connections loses to one from `new`: of the address with the most, its oldest silent one,
/// so that a flood from one host does not push out a member on
/// another (docs/PORT_AUTHENTICATION_DESIGN.md 5.4).
pub fn victim(pending: &[(Ipv4Addr, bool)], new: Ipv4Addr) -> usize {
    let count = |a| usize::from(a == new) + pending.iter().filter(|p| p.0 == a).count();
    let most = pending.iter().map(|p| count(p.0)).max().unwrap_or(0);
    let of_most = |i: &usize| count(pending[*i].0) == most;
    let mut all = (0..pending.len()).filter(of_most);
    all.clone().find(|&i| !pending[i].1).or_else(|| all.next()).unwrap_or(0)
}

impl Acceptor {
    pub fn new(port: &'static str, chan: Chan, roles: u8) -> io::Result<Acceptor> {
        Ok(Acceptor { port, chan, roles, pending: Vec::new(), ready: VecDeque::new(), bell: Waker::new()? })
    }

    /// Readable once `take` may have one.
    pub fn fd(&self) -> RawFd {
        self.bell.fd()
    }

    pub fn add(&mut self, s: TcpStream, from: Ipv4Addr) {
        if !on() {
            self.ready.push_back(Accepted { s: s.into(), from, peer: Peer::default() });
            self.bell.wake();
            return;
        }
        let known = known(from);
        let at: Vec<usize> = (0..self.pending.len()).filter(|&i| self.pending[i].known == known).collect();
        let of: Vec<_> = at.iter().map(|&i| (self.pending[i].from, self.pending[i].shaking.heard())).collect();
        let same = of.iter().filter(|x| x.0 == from).count();
        if of.len() >= if known { KNOWN } else { STRANGERS } || (!known && same >= PER_SOURCE) {
            let gone = self.pending.remove(at[victim(&of, from)]);
            refused(self.port, gone.from, "handshake pool full, evicted", true);
        }
        let shaking = Shaking::new(s, self.chan, self.roles, &self.bell);
        self.pending.push(Pending { shaking, from, known });
    }

    /// The next whose handshake ended well. The others are closed, and a line says why.
    pub fn take(&mut self) -> Option<Accepted> {
        self.bell.clear();
        let (port, ready) = (self.port, &mut self.ready);
        self.pending.retain(|p| {
            match p.shaking.ended() {
                None => return true,
                Some(Ok((s, peer))) => ready.push_back(Accepted { s, from: p.from, peer }),
                Some(Err(why)) => refused(port, p.from, &why, false),
            }
            false
        });
        let one = self.ready.pop_front();
        if !self.ready.is_empty() {
            self.bell.wake();
        }
        one
    }
}

/// A listener with a thread of its own, and its handshakes.
pub struct Port {
    listener: TcpListener,
    acceptor: Acceptor,
    epoll: Epoll,
    /// While this says so it accepts nothing (tests).
    pub held: fn() -> bool,
}

impl Port {
    pub fn new(listener: TcpListener, name: &'static str, chan: Chan, roles: u8) -> io::Result<Port> {
        let (acceptor, epoll) = (Acceptor::new(name, chan, roles)?, Epoll::new()?);
        epoll.add(listener.as_raw_fd(), EPOLLIN, 0)?;
        epoll.add(acceptor.fd(), EPOLLIN, 0)?;
        listener.set_nonblocking(true)?;
        Ok(Port { listener, acceptor, epoll, held: || false })
    }

    /// Waits for the next connection whose handshake ended well. An error is one of `accept`.
    pub fn accept(&mut self) -> io::Result<Accepted> {
        loop {
            if let Some(one) = self.acceptor.take() {
                one.s.socket().set_nonblocking(false)?;
                return Ok(one);
            }
            self.epoll.wait(None)?;
            while (self.held)() {
                thread::sleep(Duration::from_millis(5));
            }
            match self.listener.accept() {
                Ok((s, SocketAddr::V4(from))) => self.acceptor.add(s, *from.ip()),
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
        }
    }
}

/// Who answers where, by the configuration. Nothing else is dialed.
static EXPECTED: Mutex<BTreeMap<SocketAddrV4, (Chan, String)>> = Mutex::new(BTreeMap::new());

/// Where HOST:PORT is, whose certificate has that name with TLS.
pub fn member(host: &str, port: u16, chan: Chan, name: &str) -> Result<SocketAddrV4, String> {
    let v4 = |a| if let SocketAddr::V4(a) = a { Some(a) } else { None };
    let at = (host, port).to_socket_addrs().ok().and_then(|mut all| all.find_map(v4));
    let no = |why: &str| Err(format!("{host}:{port}: {why}"));
    let Some(at) = at else { return no("does not resolve to an IPv4 address") };
    if !may_dial(*at.ip()) {
        return no("not loopback, and without --tls-dir every channel is loopback only");
    }
    if on() && name.is_empty() {
        return no("in TLS mode a member is NAME@HOST:PORT");
    }
    if !name.is_empty() && !valid_name(name) {
        return no(&format!("{name} is not a member name"));
    }
    expect(at, chan, name).map(|()| at)
}

/// Refused: one address under two names, or one name at two addresses.
fn expect(at: SocketAddrV4, chan: Chan, name: &str) -> Result<(), String> {
    let mut all = EXPECTED.lock().unwrap();
    let or_none = |n: &str| if n.is_empty() { "unnamed".to_string() } else { n.into() };
    for (a, (c, n)) in all.iter() {
        if *a == at && (*c, n.as_str()) != (chan, name) {
            return Err(format!("{at} is configured as both {} and {}", or_none(n), or_none(name)));
        }
        if *a != at && !name.is_empty() && *c == chan && n == name {
            return Err(format!("{name} is configured at two addresses ({at} and another)"));
        }
    }
    all.insert(at, (chan, name.into()));
    Ok(())
}

pub fn expected(at: SocketAddrV4) -> Option<(Chan, String)> {
    EXPECTED.lock().unwrap().get(&at).cloned()
}

fn known(ip: Ipv4Addr) -> bool {
    EXPECTED.lock().unwrap().keys().any(|a| *a.ip() == ip)
}

/// Connects to one of them and shows who this is, by then. Not from a shard's thread.
pub fn dial(to: SocketAddrV4, by: Instant) -> io::Result<Stream> {
    let no = |why: &str| {
        refused("dial", *to.ip(), why, false);
        Err(ErrorKind::PermissionDenied.into())
    };
    if !may_dial(*to.ip()) {
        return no("plaintext mode dials loopback only");
    }
    let whom = expected(to);
    if on() && whom.is_none() {
        return no(&format!("no TLS channel configured for port {}", to.port()));
    }
    let left = by.saturating_duration_since(Instant::now());
    let s = TcpStream::connect_timeout(&to.into(), left.max(Duration::from_millis(1)))?;
    s.set_nodelay(true)?;
    let (chan, name) = whom.unwrap_or((Chan::Admin, String::new()));
    connect(s, chan, &name, by).or_else(|why| no(&why))
}

/// Says why, once a minute for each address; evictions count apart.
pub fn refused(port: &str, from: Ipv4Addr, why: &str, evicted: bool) {
    static SAID: Mutex<BTreeMap<(Ipv4Addr, bool), Instant>> = Mutex::new(BTreeMap::new());
    let (mut said, now) = (SAID.lock().unwrap(), Instant::now());
    if said.get(&(from, evicted)).is_none_or(|t| now - *t >= Duration::from_secs(60)) {
        said.insert((from, evicted), now);
        eprintln!("snc: {port}: TLS refused {from}: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_dates() {
        assert_eq!(time(0x17, b"700101000000Z"), Some(0));
        assert_eq!(time(0x17, b"261230215959Z"), Some(1_798_667_999));
        assert_eq!(time(0x18, b"20000229120000Z"), Some(951_825_600));
        assert_eq!(time(0x18, b"99991231235959Z"), Some(253_402_300_799));
        for bad in [&b"2612302159Z"[..], b"261230215959", b"26123021595xZ", b""] {
            assert_eq!(time(0x17, bad), None);
        }
    }

    #[test]
    fn a_peer_that_sends_slowly_is_not_waited_for_longer() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut slow = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let mut s = Stream::from(l.accept().unwrap().0);
        let sender = thread::spawn(move || {
            while slow.write_all(b"x").is_ok() {
                thread::sleep(Duration::from_millis(40))
            }
        });
        let since = Instant::now();
        let e = s.read_exact_by(&mut [0; 64], since + Duration::from_millis(200)).unwrap_err();
        assert!(matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock), "{e}");
        assert!(since.elapsed() < Duration::from_millis(1000));
        s.read_exact_by(&mut [0; 2], Instant::now() + Duration::from_secs(5)).unwrap();
        drop(s);
        sender.join().unwrap();
    }

    #[test]
    fn a_name_has_1_to_63_letters() {
        for (n, good) in [(0, false), (1, true), (63, true), (64, false)] {
            assert_eq!(valid_name(&"a".repeat(n)), good, "{n}");
        }
        assert!(valid_name("n-0.a_b") && !valid_name("N") && !valid_name("a/b") && !plain_name("a.b", b""));
    }

    #[test]
    fn a_full_pool_loses_the_oldest_silent_one_of_the_busiest_address() {
        let [a, b, c] = [1, 2, 3].map(|n| Ipv4Addr::new(10, 0, 0, n));
        for (pending, new, gone) in [
            (&[(a, false), (b, false), (b, false)][..], c, 1),
            (&[(a, false), (b, true), (b, false)], c, 2),
            (&[(a, false), (b, true), (b, true)], c, 1),
            // The new one counts for its address.
            (&[(a, false), (b, false)], b, 1),
            (&[(a, false), (b, false)], c, 0),
        ] {
            assert_eq!(victim(pending, new), gone, "{pending:?} {new}");
        }
    }

    #[test]
    fn one_address_has_one_name_and_one_name_one_address() {
        let at = |port| SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        assert_eq!(expect(at(1), Chan::Seed, "n0"), Ok(()));
        assert_eq!(expect(at(1), Chan::Seed, "n0"), Ok(()));
        assert_eq!(expect(at(1), Chan::Seed, ""), Err("127.0.0.1:1 is configured as both n0 and unnamed".to_string()));
        assert!(expect(at(1), Chan::Admin, "n0").is_err());
        assert_eq!(
            expect(at(2), Chan::Seed, "n0"),
            Err("n0 is configured at two addresses (127.0.0.1:2 and another)".to_string())
        );
        assert_eq!(expect(at(2), Chan::Admin, "n0"), Ok(()));
        assert_eq!((expect(at(3), Chan::Seed, ""), expect(at(4), Chan::Seed, "")), (Ok(()), Ok(())));
        assert_eq!(expected(at(2)), Some((Chan::Admin, "n0".into())));
        assert!(known(Ipv4Addr::LOCALHOST) && !known(Ipv4Addr::new(127, 0, 0, 2)));
    }

    #[test]
    fn without_tls_only_this_machine_is_reached() {
        let away = "not loopback, and without --tls-dir every channel is loopback only";
        assert_eq!(member("192.0.2.1", 9, Chan::Seed, ""), Err(format!("192.0.2.1:9: {away}")));
        assert_eq!(member("127.0.0.7", 9, Chan::Seed, ""), Ok(SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 7), 9)));
        let (begun, to) = (Instant::now(), SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 9));
        let refused = dial(to, begun + Duration::from_secs(5)).err().unwrap();
        assert_eq!(refused.kind(), ErrorKind::PermissionDenied);
        assert!(begun.elapsed() < Duration::from_secs(1));
    }
}
