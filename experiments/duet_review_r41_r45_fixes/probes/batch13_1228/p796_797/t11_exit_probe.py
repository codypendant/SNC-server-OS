#!/usr/bin/env python3
"""Duet probe for #797: cut_with_backlog's exit paths. Usage: t11_exit_probe.py TESTS_DIR BUILD MODE
MODE "low": the backlog never passes 1,024 (backlog() pinned to 0). MODE "missing": GAUGES answers nothing.
Checks: the original failure is raised, no load thread is left, and how long it took."""
import os
import sys
import threading
import time

sys.path.insert(0, os.path.abspath(sys.argv[1]))
sys.argv = [sys.argv[0], sys.argv[2], sys.argv[3]]
import test_two_copy as tc  # noqa: E402

mode = sys.argv[2]
if mode == "low":
    tc.backlog = lambda pr: 0
else:
    real = tc.th.ask
    tc.th.ask = lambda port, line, *a, **k: (None, 0.0) if line.startswith("GAUGES") else real(port, line, *a, **k)
pr = tc.th.Pair(proxied=True, extra=("--replica-timeout-ms", "5000"))
t0 = time.time()
try:
    tc.accounts(pr.cli[0])
    try:
        tc.cut_with_backlog(pr)
        print("NO EXCEPTION (vacuous pass)")
    except AssertionError as e:
        print(f"raised after {time.time() - t0:.1f}s: {e}")
    alive = [t for t in threading.enumerate() if t is not threading.main_thread() and t.is_alive() and not t.daemon]
    print(f"non-daemon threads left: {len(alive)}")
finally:
    pr.stop()
