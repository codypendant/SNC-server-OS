#!/usr/bin/env python3
"""Duet probe: 300 silent admin connections then HEALTH; how many of the 300 are closed, and which.
Usage: p810_evict.py BUILD (BUILD's snc_server is the engine)."""
import os, re, select, signal, socket, sys, tempfile, time
build = sys.argv[1]; sys.argv = [sys.argv[0], build]
sys.path.insert(0, "/tmp/duet810/wt/tests")
import test_server_cli as t, witness_state, test_fail_closed as fc
from ports import free_ports
work = tempfile.mkdtemp(prefix="duet810-ev-")
auth = witness_state.Authority(build, work)
(port,), (admin,) = free_ports(1), free_ports(1)
node = t.Node(["--shards", "1", "--port", str(port), "--admin-port", str(admin), *auth.args], last="snc_server shards=")
fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
for i in range(5):
    ev = int(re.search(r" adm_evicted=(\d+)", fc.ask(admin, "HEALTH"))[1])
    t0 = time.time()
    idle = [socket.create_connection(("127.0.0.1", admin), 10) for _ in range(300)]
    h = fc.ask(admin, "HEALTH"); dt = time.time() - t0
    time.sleep(0.2)
    gone = select.select(idle, [], [], 0)[0]
    print(f"burst {i}: {dt:.2f}s evicted+={int(re.search(r' adm_evicted=(\d+)', h)[1]) - ev} gone={len(gone)} "
          f"first={[idle.index(s) for s in gone][:3]} hw={re.search(r' adm_half_hw=(\d+)', h)[1]}")
    for s in idle: s.close()
    time.sleep(1)
node.stop(signal.SIGTERM); auth.stop()
