//! What a connection does once it is TLS, and which handshakes a port gives up. Who may connect is in
//! tests/test_port_auth*.py and tests/test_tls_edges.py, against both engines.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use snc_core::testdir::TestDir;
use snc_core::tls::{self, Acceptor, Chan, MEMBER, Stream};

const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;

/// This process is the member "n".
fn init() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let d = TestDir::new("tls");
        let certs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/snc_certs.sh");
        for args in [&["ca", "DIR", "lab"][..], &["issue", "DIR", "member", "n"]] {
            let args = args.iter().map(|a| if *a == "DIR" { d.path().as_os_str() } else { a.as_ref() });
            assert!(Command::new(&certs).args(args).output().unwrap().status.success());
        }
        tls::init(&d.path().join("n"), "lab", MEMBER, vec![]).unwrap();
    });
}

fn acceptor() -> Acceptor {
    init();
    Acceptor::new("test", Chan::Repl, MEMBER).unwrap()
}

fn listener() -> (TcpListener, SocketAddrV4) {
    let l = TcpListener::bind((HERE, 0)).unwrap();
    let SocketAddr::V4(at) = l.local_addr().unwrap() else { unreachable!() };
    (l, at)
}

/// Both ends of one connection.
fn pair() -> (Stream, Stream) {
    let (mut a, (l, at)) = (acceptor(), listener());
    let by = Instant::now() + Duration::from_secs(5);
    let dialed = thread::spawn(move || tls::connect(TcpStream::connect(at).unwrap(), Chan::Repl, "n", by).unwrap());
    a.add(l.accept().unwrap().0, HERE);
    loop {
        if let Some(one) = a.take() {
            assert_eq!((one.peer.role, &*one.peer.name), (MEMBER, "n"));
            one.s.socket().set_nonblocking(false).unwrap();
            return (dialed.join().unwrap(), one.s);
        }
        assert!(Instant::now() < by);
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn what_the_socket_does_not_take_is_owed_and_nothing_is_lost() {
    let (mut a, mut b) = pair();
    a.socket().set_nonblocking(true).unwrap();
    let all: Vec<u8> = (0..20_000_000u32).map(|i| (i ^ i >> 8 ^ i >> 16) as u8).collect();
    let mut at = 0;
    while let Ok(n) = a.write(&all[at..]) {
        at += n;
    }
    assert!(at < all.len() && a.owes());
    assert_eq!(a.write(b"x").unwrap_err().kind(), ErrorKind::WouldBlock); // it does not pile up here
    let want = all.clone();
    let reader = thread::spawn(move || {
        let mut got = vec![0; want.len()];
        b.read_exact(&mut got).unwrap();
        assert!(got == want);
    });
    while at < all.len() || a.owes() {
        match if at < all.len() { a.write(&all[at..]) } else { a.flush().map(|()| 0) } {
            Ok(n) => at += n,
            Err(e) => assert_eq!(e.kind(), ErrorKind::WouldBlock),
        }
    }
    reader.join().unwrap();
}

#[test]
fn what_is_decrypted_and_not_read_is_said_to_be_there() {
    let (mut a, mut b) = pair();
    a.write_all(&[7; 100]).unwrap();
    let mut some = [0; 60];
    assert!(!b.holds());
    b.read_exact(&mut some).unwrap();
    assert!(b.holds()); // no poll shows it
    b.read_exact(&mut some[..40]).unwrap();
    assert!(!b.holds());
}

#[test]
fn a_kept_connection_ends_after_an_hour() {
    let (a, _b) = pair();
    let (now, until) = (SystemTime::now(), a.kept_until());
    let left = until.duration_since(now).unwrap().as_secs();
    assert!((3590..=3600).contains(&left), "{left}");
    assert!(a.may_stay(until, "here") && !a.may_stay(now, "here"));
}

/// `n` silent connections, the i-th from the address `from(i)`. After how long each ended.
fn silent(n: usize, from: impl Fn(usize) -> Ipv4Addr) -> Vec<Duration> {
    let (mut a, (l, at)) = (acceptor(), listener());
    let mut ends = Vec::new();
    for i in 0..n {
        ends.push((TcpStream::connect(at).unwrap(), Instant::now()));
        a.add(l.accept().unwrap().0, from(i));
    }
    let ended = ends.into_iter().map(|(mut s, since)| {
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        thread::spawn(move || (s.read(&mut [0]).unwrap(), since.elapsed()))
    });
    let ended: Vec<_> = ended.collect();
    let done = ended.into_iter().map(|t| t.join().unwrap()).inspect(|e| assert_eq!(e.0, 0)).map(|e| e.1).collect();
    assert!(a.take().is_none());
    done
}

#[test]
fn a_full_port_gives_up_silent_connections_and_none_lasts_longer_than_a_second() {
    init();
    let known = Ipv4Addr::new(127, 0, 0, 9);
    tls::member("127.0.0.9", 1, Chan::Repl, "m").unwrap();
    let stranger = |i: usize| Ipv4Addr::new(10, 0, 0, i as u8);
    for (what, ended, lost) in [
        ("4 of a member", silent(6, |_| known), 2),
        ("4 of a stranger", silent(6, |_| stranger(1)), 2),
        ("64 strangers", silent(67, stranger), 3),
        ("a member among 64 strangers", silent(68, |i| if i < 4 { known } else { stranger(i) }), 0),
    ] {
        for (i, t) in ended.iter().map(Duration::as_millis).enumerate() {
            assert!(if i < lost { t < 700 } else { (950..2000).contains(&t) }, "{what}: {i} after {t} ms");
        }
    }
}

#[test]
fn the_one_that_said_something_stays() {
    let (mut a, (l, at)) = (acceptor(), listener());
    let mut ends = Vec::new();
    for i in 0..5 {
        let mut s = TcpStream::connect(at).unwrap();
        s.write_all(if i == 0 { &[22] } else { &[] }).unwrap();
        ends.push(s);
        a.add(l.accept().unwrap().0, Ipv4Addr::new(10, 0, 1, 1));
        thread::sleep(Duration::from_millis(30));
    }
    for (s, open) in ends.iter_mut().zip([true, false, true, true, true]) {
        s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        assert_eq!(s.read(&mut [0]).map_err(|e| e.kind()), if open { Err(ErrorKind::WouldBlock) } else { Ok(0) });
    }
}

#[test]
fn only_a_configured_member_is_dialed_and_not_waited_for_longer_than_allowed() {
    init();
    let (_l, at) = listener();
    let soon = || Instant::now() + Duration::from_millis(300);
    let refused = |at| tls::dial(at, soon()).err().unwrap().kind();
    let begun = Instant::now();
    assert_eq!(refused(at), ErrorKind::PermissionDenied);
    assert!(begun.elapsed() < Duration::from_millis(200));
    let said = |name| tls::member("127.0.0.1", at.port(), Chan::Repl, name).unwrap_err();
    assert_eq!(said(""), format!("{at}: in TLS mode a member is NAME@HOST:PORT"));
    assert_eq!(said("N"), format!("{at}: N is not a member name"));
    assert_eq!(tls::member("127.0.0.1", at.port(), Chan::Repl, "silent"), Ok(at));
    let begun = Instant::now();
    assert_eq!(refused(at), ErrorKind::PermissionDenied);
    assert!((290..900).contains(&begun.elapsed().as_millis()), "{:?}", begun.elapsed());
}
