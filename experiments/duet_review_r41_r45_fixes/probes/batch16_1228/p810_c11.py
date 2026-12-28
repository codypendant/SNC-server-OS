#!/usr/bin/env python3
"""Duet probe: run test_server_cli.c11 alone N times. Usage: p810_c11.py BUILD N (BUILD's snc_server is the engine)."""
import os, sys, tempfile, shutil
build, n = sys.argv[1], int(sys.argv[2])
sys.argv = [sys.argv[0], build]
sys.path.insert(0, "/tmp/duet810/wt/tests")
import test_server_cli as t, witness_state
from ports import free_ports
ok = 0
for i in range(n):
    work = tempfile.mkdtemp(prefix="duet810-c11-")
    auth = witness_state.Authority(build, work)
    try:
        (port,) = free_ports(1)
        t.c11(work, auth.args, port)
        ok += 1
    except AssertionError as e:
        print("FAIL", i, repr(e)[:300])
    finally:
        auth.stop() if hasattr(auth, "stop") else None
        shutil.rmtree(work, ignore_errors=True)
print(f"c11 passed {ok}/{n}")
