//! A control plane of one member that says what a test has it say.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;

use crate::server::SHARDS;
use snc_core::testdir::ID;

pub struct Plane {
    pub at: String,
}

/// Two groups of one node each: node 1, and node 2 whose links are at `links`.
pub fn map(epoch: u64, links: [u16; 2]) -> String {
    let (c, a, b) = ("ab".repeat(16), "11".repeat(16), "22".repeat(16));
    let [one, two] = links;
    format!(
        "v2 cluster={c} epoch={epoch} nodes=1@127.0.0.1:0,2@127.0.0.1:0 \
         groups={SHARDS}/{a}/1:{one}:0,{SHARDS}/{b}/2:{two}:0 slots=0*2048,1*2048"
    )
}

impl Plane {
    pub fn new(map: String) -> Plane {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap().to_string();
        thread::spawn(move || {
            let block = AtomicU64::new(1 << 32);
            for mut s in l.incoming().map(Result::unwrap) {
                let mut line = String::new();
                let _ = BufReader::new(&s).read_line(&mut line);
                let said = match line.trim().split_once(' ') {
                    Some(("PLACEMENT", "GET")) => format!("MAP {map}"),
                    Some(("PLACEMENT", _)) => format!("STATE 1 {map}"),
                    Some(("LEASES", take)) => {
                        let want: u64 = take.strip_prefix("TAKE ").unwrap().parse().unwrap();
                        let lo = block.fetch_add(want, Relaxed);
                        format!("BLOCK {lo} {} {ID:016x}", lo + want)
                    }
                    _ => "NO unknown request".into(),
                };
                let _ = writeln!(s, "{said}");
            }
        });
        Plane { at }
    }
}
