#!/usr/bin/env python3
"""Duet probe #794: client port taken / admin port taken: output and files left, each engine, new directory."""
import os, shutil, socket, subprocess, sys, tempfile
sys.path.insert(0, "/tmp/duet794/wt/tests")
BUILD = "/tmp/duet794/build"
import witness_state, ports
ENG = {"C": f"{BUILD}/snc_server", "R": "/tmp/duet794/target/release/snc_rs_server"}
work = tempfile.mkdtemp(prefix="c794-", dir="/tmp/duet794")
auth = witness_state.Authority(BUILD, work)
s = socket.socket(); s.bind(("127.0.0.1", 0)); s.listen(); taken = s.getsockname()[1]
try:
    for what in ("client", "admin"):
        for e in "CR":
            d = f"{work}/{what}{e}"
            port = taken if what == "client" else ports.free_ports(1)[0]
            admin = taken if what == "admin" else 0
            r = subprocess.run([ENG[e], "--shards", "1", "--port", str(port), "--admin-port", str(admin), "--data-dir", d, *auth.args],
                               capture_output=True, text=True, timeout=30)
            print(f"== {what} port taken, {e}: rc={r.returncode}")
            print("   stderr:", r.stderr.replace(d, "<D>").replace(str(taken), "<TAKEN>").strip().splitlines())
            print("   files:", sorted(os.listdir(d)) if os.path.exists(d) else "no dir")
finally:
    s.close(); auth.stop(); shutil.rmtree(work)
