#!/usr/bin/env python3
"""Duet probe #794: Rust at #791 (base) vs #794 (head) vs C++: placement lines on a new dir, client port taken."""
import os, shutil, socket, subprocess, sys, tempfile, signal
sys.path.insert(0, "/tmp/duet794/wt/tests")
BUILD = "/tmp/duet794/build"
import witness_state, ports
ENG = {"C": f"{BUILD}/snc_server", "R791": "/tmp/duet794/target791/release/snc_rs_server", "R794": "/tmp/duet794/target/release/snc_rs_server"}
work = tempfile.mkdtemp(prefix="b794-", dir="/tmp/duet794")
auth = witness_state.Authority(BUILD, work)
try:
    for e in ENG:
        for n in (1, 4):
            d = f"{work}/new{e}{n}"
            port, admin = ports.free_ports(1, 4)[0], ports.free_ports(1)[0]
            p = subprocess.Popen([ENG[e], "--shards", str(n), "--port", str(port), "--admin-port", str(admin), "--data-dir", d, *auth.args],
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            for line in p.stdout:
                if line.startswith("space uuid"): break
            p.send_signal(signal.SIGTERM); _, err = p.communicate(timeout=30)
            print(f"{e} shards={n} new dir: placement lines={err.count('superblock placement')} rc={p.returncode}")
    s = socket.socket(); s.bind(("127.0.0.1", 0)); s.listen(); taken = s.getsockname()[1]
    for e in ENG:
        d = f"{work}/cp{e}"
        r = subprocess.run([ENG[e], "--shards", "1", "--port", str(taken), "--data-dir", d, *auth.args], capture_output=True, text=True, timeout=30)
        print(f"{e} client port taken: rc={r.returncode} last={r.stderr.strip().splitlines()[-1].replace(str(taken),'<T>')!r} dir={'made' if os.path.exists(d) else 'none'}")
    s.close()
finally:
    auth.stop(); shutil.rmtree(work)
