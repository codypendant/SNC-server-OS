//! The admin port of one node without replication (tools/admin_loop.h): one request line per connection, answered
//! from facts fixed at start, so nothing here waits for the shard.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const READ: Duration = Duration::from_millis(500);
const WRITE: Duration = Duration::from_secs(5);
const LINE_MAX: usize = 64 << 10;
const HALF_MAX: usize = 256;

/// Connections whose line is incomplete, oldest first.
type Half = Mutex<VecDeque<(u64, Arc<TcpStream>)>>;

struct Node {
    uuid: String,
    leases: String,
    shards: usize,
    durable: bool,
}

pub fn start(listener: TcpListener, uuid: String, (lo, hi): (u64, u64), shards: usize, durable: bool) {
    let node = Node { uuid, shards, durable, leases: format!("{lo}-{hi}") };
    thread::spawn(move || serve(&listener, &Arc::new(node)));
}

fn serve(listener: &TcpListener, node: &Arc<Node>) {
    let half = Arc::new(Half::default());
    let evict = |half: &mut VecDeque<(u64, Arc<TcpStream>)>| {
        if let Some((_, s)) = half.pop_front() {
            let _ = s.shutdown(Shutdown::Both);
        }
    };
    for (id, s) in (0u64..).zip(listener.incoming()) {
        let Ok(s) = s else {
            evict(&mut half.lock().unwrap());
            thread::sleep(Duration::from_millis(10));
            continue;
        };
        let s = Arc::new(s);
        {
            let mut half = half.lock().unwrap();
            if half.len() >= HALF_MAX {
                evict(&mut half);
            }
            half.push_back((id, s.clone()));
        }
        let (all, node) = (half.clone(), node.clone());
        let spawned = thread::Builder::new().spawn(move || {
            let line = read_line(&s);
            all.lock().unwrap().retain(|h| h.0 != id);
            if let Some(line) = line {
                let reply = line.map_or("NO line too long".into(), |l| answer(&l, &node));
                let _ = s.set_write_timeout(Some(WRITE));
                let _ = (&*s).write_all((reply + "\n").as_bytes());
            }
        });
        if spawned.is_err() {
            half.lock().unwrap().retain(|h| h.0 != id);
        }
    }
}

/// The request line; None when it is not whole within READ, Some(None) when it is too long.
fn read_line(s: &TcpStream) -> Option<Option<Vec<u8>>> {
    let end = Instant::now() + READ;
    let mut line = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let left = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
        s.set_read_timeout(Some(left)).ok()?;
        match (&*s).read(&mut buf) {
            Ok(0) => return None,
            Ok(n) => {
                if let Some(nl) = buf[..n].iter().position(|&c| c == b'\n') {
                    line.extend_from_slice(&buf[..nl]);
                    return Some(Some(line));
                }
                line.extend_from_slice(&buf[..n]);
                if line.len() > LINE_MAX {
                    return Some(None);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

fn answer(line: &[u8], Node { uuid, leases, shards, durable }: &Node) -> String {
    let (copies, achievable) = if *durable { (1, "local") } else { (0, "none") };
    let verb = line.split(|&c| c == b' ').next().unwrap_or_default();
    match (line, verb) {
        (b"HEALTH", _) => format!("role=n term=0 uuid={uuid} epoch=1 leases={leases} shards={shards}"),
        (b"STATUS", _) => format!(
            "role=n term=0 uuid={uuid} shards={shards} live=0 degraded=0 blocked=0 epoch=1 leases={leases} unproven=0 proven=0 \
             min_copies={copies} achievable={achievable} reduced=0"
        ),
        (b"RESOURCES", _) | (_, b"GAUGES" | b"AUDIT") => {
            format!("NO {} is not built yet: needs the Stage 1 shard loop", String::from_utf8_lossy(verb))
        }
        (_, b"PROMOTE") => "NO not a standby".into(),
        _ => "NO unknown request".into(),
    }
}
