//! What a connection does once it is TLS, and which handshakes a port gives up. Who may connect is in
//! tests/test_port_auth*.py and tests/test_tls_edges.py, against both engines.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use snc_core::testdir::TestDir;
use snc_core::tls::{self, Acceptor, Chan, MEMBER, Stream};
use snc_core::witness::kept::Kept;
use snc_core::witness::net::{read_line, write_line};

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

const LONG: Duration = Duration::from_secs(2);

type Script = dyn Fn(&mut Stream, usize) -> Option<()> + Send + Sync;

/// The wire to the witness passes on a few bytes at a time: of its answers, of what it is asked.
static TRICKLE: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

/// The far end of a wire.
fn wire(near: TcpStream) -> TcpStream {
    let (l, at) = listener();
    let (to, far) = (TcpStream::connect(at).unwrap(), l.accept().unwrap().0);
    for (way, from, to) in [(0, to.try_clone(), near.try_clone()), (1, Ok(near), Ok(to))] {
        let (mut from, mut to): (TcpStream, TcpStream) = (from.unwrap(), to.unwrap());
        thread::spawn(move || {
            let mut b = vec![0; 1 << 20];
            while let Ok(n) = from.read(&mut b)
                && n != 0
            {
                // Each wait is well within what a request below may take, and two are not.
                let slow = TRICKLE[way].load(Relaxed);
                for part in b[..n].chunks(if slow { n.div_ceil(3) } else { n }) {
                    if to.write_all(part).is_err() {
                        return;
                    }
                    thread::sleep(Duration::from_millis(if slow { 200 } else { 0 }));
                }
            }
            let _ = (to.shutdown(Shutdown::Both), from.shutdown(Shutdown::Both));
        });
    }
    far
}

/// A witness that does `script` with its n-th connection, from 1. How many there were. One at a time: a name has one
/// address.
fn witness(
    script: impl Fn(&mut Stream, usize) -> Option<()> + Send + Sync + 'static,
) -> (Kept, Arc<AtomicUsize>, MutexGuard<'static, ()>) {
    static TURN: Mutex<()> = Mutex::new(());
    static NOW: Mutex<Option<(Arc<Script>, Arc<AtomicUsize>)>> = Mutex::new(None);
    static AT: OnceLock<SocketAddrV4> = OnceLock::new();
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let count = Arc::new(AtomicUsize::new(0));
    *NOW.lock().unwrap() = Some((Arc::new(script), count.clone()));
    let at = *AT.get_or_init(|| {
        init();
        let (l, at) = listener();
        tls::member("127.0.0.1", at.port(), Chan::Witness, "n").unwrap();
        thread::spawn(move || {
            for s in l.incoming() {
                let (script, count) = NOW.lock().unwrap().clone().unwrap();
                let n = count.fetch_add(1, Relaxed) + 1;
                thread::spawn(move || {
                    let mut a = Acceptor::new("test", Chan::Witness, MEMBER).unwrap();
                    a.add(wire(s.unwrap()), HERE);
                    let mut one = loop {
                        match a.take() {
                            Some(one) => break one.s,
                            None => thread::sleep(Duration::from_millis(1)),
                        }
                    };
                    one.socket().set_nonblocking(false).unwrap();
                    script(&mut one, n)
                });
            }
        });
        at
    });
    (Kept::new(at), count, turn)
}

/// The next request, without its number, and the number.
fn request(s: &mut Stream) -> Option<(String, String)> {
    let line = String::from_utf8(read_line(s, LONG).ok()?).unwrap();
    let (seq, rest) = line.strip_prefix("K ")?.split_once(' ')?;
    Some((rest.into(), seq.into()))
}

fn say(s: &mut Stream, line: &str) -> Option<()> {
    write_line(s, line.as_bytes()).ok()
}

/// It agrees to keep the connection.
fn keep(s: &mut Stream) -> Option<()> {
    (read_line(s, LONG).ok()? == b"KEEP 1").then_some(())?;
    say(s, "OK keep")
}

/// And answers `n` requests.
fn answer(s: &mut Stream, n: usize) -> Option<()> {
    for _ in 0..n {
        let (what, seq) = request(s)?;
        say(s, &format!("{seq} {what}-kept"))?;
    }
    Some(())
}

/// What came back, and "" when nothing did.
fn said(k: &Kept, line: &str, patience: Duration) -> String {
    k.ask(line.as_bytes(), patience).map_or(String::new(), |r| String::from_utf8(r).unwrap())
}

#[test]
fn one_connection_answers_request_after_request() {
    let (k, count, _turn) = witness(|s, _| keep(s).and_then(|()| answer(s, 3)));
    for what in ["A", "B", "C"] {
        assert_eq!(said(&k, what, LONG), format!("{what}-kept"));
    }
    // The other end closed it, which shows before the next request goes out.
    thread::sleep(Duration::from_millis(100));
    assert_eq!((said(&k, "D", LONG), count.load(Relaxed)), ("D-kept".into(), 2));
}

#[test]
fn where_none_is_kept_each_request_has_its_own() {
    let (k, count, _turn) = witness(|s, n| {
        let line = String::from_utf8(read_line(s, LONG).ok()?).unwrap();
        say(s, &if n == 1 { "NO keep full".into() } else { format!("{line}-alone") })
    });
    assert_eq!(said(&k, "A", LONG), "A-alone");
    assert_eq!(said(&k, "B", LONG), "B-alone"); // and is not asked to keep one again at once
    assert_eq!(count.load(Relaxed), 3);
}

#[test]
fn a_second_request_does_not_wait_for_the_first() {
    let (k, count, _turn) = witness(|s, n| {
        if n == 2 {
            let line = String::from_utf8(read_line(s, LONG).ok()?).unwrap();
            return say(s, &format!("{line}-alone"));
        }
        keep(s)?;
        thread::sleep(Duration::from_millis(500));
        answer(s, 1)
    });
    thread::scope(|t| {
        let first = t.spawn(|| said(&k, "A", LONG));
        while count.load(Relaxed) == 0 {
            thread::yield_now();
        }
        let since = Instant::now();
        assert_eq!(said(&k, "B", LONG), "B-alone");
        assert!(since.elapsed() < Duration::from_millis(400));
        assert_eq!(first.join().unwrap(), "A-kept");
    });
}

#[test]
fn a_connection_whose_answer_is_not_understood_is_not_used_again() {
    for (reply, want) in [
        ("SEQ NO bad request", "NO bad request"),
        ("SEQ NO unknown request", "NO unknown request"),
        ("7 A", ""),
        ("A", ""),
        ("SEQ A\nmore", ""),
    ] {
        let (k, count, _turn) = witness(move |s, n| {
            keep(s)?;
            if n == 1 {
                let (_, seq) = request(s)?;
                say(s, &reply.replace("SEQ", &seq))?;
            }
            answer(s, 1)
        });
        assert_eq!(said(&k, "A", LONG), want, "{reply}");
        assert_eq!((said(&k, "B", LONG), count.load(Relaxed)), ("B-kept".into(), 2), "{reply}");
    }
}

#[test]
fn only_a_read_is_asked_again_when_the_connection_ends_under_it() {
    for (what, want) in [("READ x", "READ x-alone"), ("PREPARE x", "")] {
        let (k, count, _turn) = witness(|s, n| {
            if n == 2 {
                let line = String::from_utf8(read_line(s, LONG).ok()?).unwrap();
                return say(s, &format!("{line}-alone"));
            }
            keep(s)?;
            answer(s, 1)?;
            request(s).map(|_| ())
        });
        assert_eq!(said(&k, "A", LONG), "A-kept");
        assert_eq!(said(&k, what, LONG), want);
        assert_eq!(count.load(Relaxed), if want.is_empty() { 1 } else { 2 });
    }
}

#[test]
fn a_request_ends_in_time_whatever_is_slow() {
    for slow in ["hello", "request", "reply", "alone"] {
        let (k, _, _turn) = witness(move |s, n| {
            let late = |at| thread::sleep(Duration::from_millis(if slow == at { 600 } else { 0 }));
            if slow == "alone" {
                read_line(s, LONG).ok()?;
                thread::sleep(Duration::from_millis(if n == 1 { 150 } else { 600 }));
                return say(s, "NO keep full");
            }
            late("hello");
            keep(s)?;
            late("request");
            let (_, seq) = request(s)?;
            late("reply");
            say(s, &format!("{seq} A"))
        });
        let what = "A".repeat(if slow == "request" { 32 << 20 } else { 1 });
        let since = Instant::now();
        assert_eq!(said(&k, &what, Duration::from_millis(300)), "", "{slow}");
        let took = since.elapsed().as_millis();
        assert!((290..450).contains(&took), "{slow}: {took} ms");
    }
}

/// Though every part of it comes in time.
#[test]
fn a_request_in_small_pieces_ends_in_time_and_is_not_made_again() {
    for (way, what) in [(0, "PREPARE x".to_string()), (1, "PREPARE ".to_string() + &"x".repeat(32 << 20))] {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (k, count, _turn) = witness({
            let asked = asked.clone();
            move |s, _| {
                keep(s)?;
                loop {
                    let (what, seq) = request(s)?;
                    asked.lock().unwrap().push(what[..9].to_string());
                    say(s, &format!("{seq} done"))?;
                }
            }
        });
        assert_eq!(said(&k, "PREPARE a", LONG), "done");
        TRICKLE[way].store(true, Relaxed);
        let since = Instant::now();
        assert_eq!(said(&k, &what, Duration::from_millis(300)), "", "{way}");
        let took = since.elapsed().as_millis();
        TRICKLE[way].store(false, Relaxed);
        assert!((290..390).contains(&took), "{way}: {took} ms");
        // What is left of it is for nobody: the next goes by another connection.
        assert_eq!((said(&k, "PREPARE b", LONG), count.load(Relaxed)), ("done".into(), 2), "{way}");
        thread::sleep(Duration::from_millis(500));
        let asked = asked.lock().unwrap();
        assert!(asked.iter().filter(|a| *a == "PREPARE x").count() == 1 - way, "{way}: {asked:?}");
    }
}
