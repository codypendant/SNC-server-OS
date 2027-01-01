//! What a node keeps of the placement map (`node`, `placement`, `links_generation`), killed before every step of writing
//! it.
#![cfg(feature = "faults")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use snc_core::testdir::{ID, TestDir, free_ports};

/// A control plane of one member: the map at this epoch, or none of epoch 0.
struct Plane {
    at: String,
    epoch: Arc<AtomicU64>,
}

fn map(epoch: u64) -> String {
    let (c, a, b) = ("ab".repeat(16), "11".repeat(16), "22".repeat(16));
    format!(
        "v1 cluster={c} epoch={epoch} nodes=1@127.0.0.1:0,2@127.0.0.1:0 groups=1/{a}/1:7000:0,1/{b}/2:7001:0 \
         slots=0*{},1*{}",
        4096 - epoch,
        epoch
    )
}

impl Plane {
    fn new() -> Plane {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (at, epoch) = (l.local_addr().unwrap().to_string(), Arc::new(AtomicU64::new(1)));
        let now = epoch.clone();
        std::thread::spawn(move || {
            let block = Mutex::new(1u64 << 32);
            for mut s in l.incoming().map(Result::unwrap) {
                let mut line = String::new();
                let _ = BufReader::new(&s).read_line(&mut line);
                let said = match (line.trim(), now.load(Relaxed)) {
                    (_, 0) => continue,
                    ("PLACEMENT GET", epoch) => format!("MAP {}", map(epoch)),
                    (take, _) => {
                        let want: u64 = take.strip_prefix("LEASES TAKE ").unwrap().parse().unwrap();
                        let mut next = block.lock().unwrap();
                        *next += want;
                        format!("BLOCK {} {} {ID:016x}", *next - want, *next)
                    }
                };
                let _ = writeln!(s, "{said}");
            }
        });
        Plane { at, epoch }
    }
}

struct Node(Child, Receiver<String>);

impl Node {
    fn start(dir: &Path, plane: &Plane, id: u32, fault: Option<String>) -> Node {
        let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"));
        c.args(["--control", &plane.at, "--node-id", &id.to_string(), "--lease-authority", &format!("{ID:x}")]);
        c.args(["--port", &free_ports(1).to_string(), "--data-dir"]).arg(dir);
        c.envs(fault.map(|f| ("SNC_FAULT", f))).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut c = c.spawn().unwrap();
        let (tx, rx) = channel();
        let err = BufReader::new(c.stderr.take().unwrap());
        std::thread::spawn(move || err.lines().map_while(Result::ok).try_for_each(|l| tx.send(l)));
        Node(c, rx)
    }

    /// Whether it came so far as to say this; what it said until then.
    fn says(&self, what: &str) -> (bool, String) {
        let mut all = String::new();
        loop {
            match self.1.recv_timeout(Duration::from_secs(20)) {
                Ok(l) => {
                    all += &(l + "\n");
                    if all.contains(what) {
                        return (true, all);
                    }
                }
                Err(_) => return (false, all),
            }
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

const UP: &str = "snc_rs_server: ports ";

/// The epoch of the map kept there; 0: none. Never half a file.
fn kept(dir: &Path) -> u64 {
    let Ok(text) = fs::read_to_string(dir.join("placement")) else { return 0 };
    let epoch = (1..=2).find(|&e| text == map(e) + "\n");
    epoch.unwrap_or_else(|| panic!("{text}"))
}

fn killed_at(point: &str) -> u32 {
    for n in 1.. {
        let (d, plane) = (TestDir::new(&format!("cluster-{point}")), Plane::new());
        let (dir, tag) = (d.path(), format!("{point} {n}"));
        let node = Node::start(dir, &plane, 1, Some(format!("{point}:{n}:kill")));
        let (up, _) = node.says(UP);
        if up {
            plane.epoch.store(2, Relaxed);
            let (adopted, said) = node.says("snc: placement epoch 2 adopted (was 1)");
            if adopted {
                assert_eq!(kept(dir), 2);
                return n;
            }
            assert!(said.contains("fault injected"), "{tag}: {said}");
        }
        drop(node);
        let had = kept(dir);
        // The map was written first, then whose directory it is.
        let whose = fs::read_to_string(dir.join("node")).ok();
        assert!(whose.as_deref().is_none_or(|w| w == "1\n" && had != 0), "{tag}: {whose:?}");
        if whose.is_some() {
            let (_, said) = Node::start(dir, &plane, 2, None).says("control: ");
            assert!(said.contains("control: this data directory belongs to node 1\n"), "{tag}: {said}");
        }
        let (up, said) = Node::start(dir, &plane, 1, None).says(UP);
        assert!(up, "{tag}: {said}");
        assert_eq!(kept(dir), plane.epoch.load(Relaxed), "{tag}");
        assert!(dir.join("links_generation").exists(), "{tag}");
    }
    unreachable!()
}

#[test]
fn killed_before_any_step_of_keeping_its_map_a_node_has_the_old_or_the_new_one() {
    std::thread::scope(|t| {
        let all = ["file-write", "file-rename", "sync-dir"].map(|p| (p, t.spawn(move || killed_at(p))));
        for (p, done) in all {
            let n = done.join().unwrap();
            assert!(n >= 5, "{p}: only {n}"); // the map, the node's ID, the generation, the role, the next map
        }
    });
}

#[test]
fn without_the_control_plane_a_node_starts_from_the_map_it_kept_or_not_at_all() {
    let (d, plane) = (TestDir::new("cluster-alone"), Plane::new());
    let first = Node::start(d.path(), &plane, 1, None);
    assert!(first.says(UP).0);
    drop(first);
    fs::write(d.path().join("placement"), "v1 cluster=").unwrap();
    let (_, said) = Node::start(d.path(), &plane, 1, None).says("control: ");
    assert!(said.contains("control: the stored placement map is malformed: "), "{said}");
    fs::remove_file(d.path().join("placement")).unwrap();
    plane.epoch.store(0, Relaxed);
    let (_, said) = Node::start(d.path(), &plane, 1, None).says("control: ");
    assert!(said.contains("control: no control member answered, and no map is stored\n"), "{said}");
}
