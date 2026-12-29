//! The C++ programs a test needs beside its own.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use snc_core::lease::Leases;
use snc_core::testdir::free_ports;

pub fn cxx_bin() -> PathBuf {
    std::env::var_os("SNC_CXX_SERVER").expect("set SNC_CXX_SERVER to a built snc_server").into()
}

/// A one-witness lease authority beside the C++ server (docs/AFR_LEASE_BLOCKS_FIRST_START.md LB-3),
/// its identity asked once and pinned for every start.
pub struct Authority {
    child: Child,
    pub port: u16,
    pub id: String,
}

impl Authority {
    pub fn start(bin: &Path, state: &Path) -> Authority {
        let port = free_ports(1);
        let child = Command::new(bin.with_file_name("snc_witness"))
            .args(["--port", &port.to_string(), "--new-state", "1", "--state"])
            .arg(state)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let id = loop {
            let out = Command::new(bin.with_file_name("snc_ctl"))
                .args(["--control", &format!("127.0.0.1:{port}"), "lease-authority"])
                .output()
                .unwrap();
            if out.status.success() {
                break String::from_utf8(out.stdout).unwrap().trim().to_string();
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "no lease authority identity from snc_witness on {port}"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        Authority { child, port, id }
    }

    pub fn leases(&self) -> Leases {
        Leases::from_witnesses(u64::from_str_radix(&self.id, 16).unwrap(), vec![([127, 0, 0, 1], self.port).into()])
    }
}

impl Drop for Authority {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
