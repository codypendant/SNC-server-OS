#!/usr/bin/env python3
"""A sync pair of an old and a new build (docs/RUST_STAGE3_DESIGN.md, S3-1): deposit 10 in a session, SIGKILL the
primary and start it again, then ask the promoted node for the same sequence number again, as the same and as another request. OLD is a
build from before S3-1.

Usage: mixed_pair.py NEW_BUILD_DIR OLD_BUILD_DIR"""
import os
import shutil
import signal
import struct
import sys
import tempfile
import time

NEW, OLD = (os.path.abspath(d) for d in sys.argv[1:3])
sys.argv = [sys.argv[0], NEW]
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests"))
import test_health as th  # noqa: E402
import test_retry_refund as rr  # noqa: E402

for primary, standby in ((NEW, OLD), (OLD, NEW), (NEW, NEW)):
    both = tempfile.mkdtemp(prefix="snc-mixed-")
    for tool in ("snc_witness", "snc_ctl"):
        os.symlink(f"{NEW}/{tool}", f"{both}/{tool}")
    with open(f"{both}/snc_server", "w") as f:
        f.write(f'#!/bin/sh\ncase "$*" in */n1*) exec {standby}/snc_server "$@";; esac\nexec {primary}/snc_server "$@"\n')
    os.chmod(f"{both}/snc_server", 0o755)
    th.BUILD = both
    pr = th.Pair()
    try:
        c = rr.Client(pr.cli[0])
        a = c.create(1000)
        sid = c.ask(rr.OPEN)[3]
        ask = lambda c, cents: c.ask(rr.EXEC, rr.DEPOSIT, a, sid + struct.pack("<Q", 1) + rr.amount(cents), rr.SEQUENCED)  # noqa: E731
        assert ask(c, 10)[0] == 0
        pr.nodes[0].signal(signal.SIGKILL)
        t = time.time()
        while pr.state()[1:3] != (1, 1):
            assert time.time() - t < 30, "no promotion"
            time.sleep(0.05)
        # An answer from the session waits for both copies, so the failed node has to come back.
        pr.nodes[0].p.wait()
        pr.nodes[0] = th.Proc([f"{both}/snc_server"] + pr.args[0])
        assert pr.wait_ready(30, 1), pr.nodes[0].text()
        c, r = rr.Client(pr.cli[1]), None
        while r is None or r[0] in (11, 12):
            r = c.ask(rr.EXEC, rr.BALANCE, a)
            time.sleep(0.05)
        say = lambda r: f"status {r[0]}{' REPLAYED' if r[2] & 4 else ''}"  # noqa: E731
        name = {NEW: "new", OLD: "old"}
        print(f"primary {name[primary]}, standby {name[standby]}: the same: {say(ask(c, 10))}, deposit 500: {say(ask(c, 500))}, "
              f"balance {c.balance(a)}", flush=True)
    finally:
        pr.stop()
        shutil.rmtree(both)
