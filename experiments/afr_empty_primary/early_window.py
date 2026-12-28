#!/usr/bin/env python3
"""AFR-R-59, the early window (docs/AFR_EMPTY_PRIMARY.md 6): a new group's
primary passes the founding check, every witness dies before one records it,
and the client writes. Then the primary's directory is lost, the witnesses
return and node 1 starts again. Prints whether the write was acknowledged,
what the record says, and what node 1 answers.

Usage: early_window.py BUILD_DIR RUNS"""
import os
import shutil
import sys
import tempfile
import time

BUILD, RUNS = sys.argv[1], int(sys.argv[2])
sys.argv = [sys.argv[0], BUILD]
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests"))
import test_fail_closed as fc  # noqa: E402


class Cluster(fc.Cluster):
    first = True

    def start(self, k, standby_of=None, extra=(), bin_dir=None):
        super().start(k, standby_of, extra, bin_dir)
        if k == 1 and self.first:
            self.first = False
            self.oid = None
            # Printed after the founding check and every other start-up question to the witnesses.
            end = time.time() + 20
            while "lease authority verified" not in open(f"{self.work}/n1.log").read():
                assert time.time() < end, "node 1 never reached its standby"
                time.sleep(0.001)
            self.control_down()
            end = time.time() + 6
            while self.oid is None and time.time() < end:
                try:
                    self.oid = fc.create_here(self.client[1])
                except (OSError, AssertionError, RuntimeError):
                    time.sleep(0.02)
            if self.oid is None:
                print("   primary's log:", open(f"{self.work}/n1.log").read()[-900:])


for i in range(RUNS):
    work = tempfile.mkdtemp(prefix="snc-early-")
    c = Cluster(work, groups=1, ha=True, async_replica=False, v2=True)
    try:
        print(f"run {i + 1}: write acknowledged with no witness up: {c.oid is not None}")
        if c.oid:
            c.kill(1)
            c.control_up()
            time.sleep(1)
            print("   record before the restart:", fc.ask(c.wports[0], "READ ha/0"))
            os.rename(f"{work}/n1", f"{work}/n1.lost")
            c.start(1)
            seen = []
            end = time.time() + 6
            while time.time() < end and c.server[1].poll() is None:
                try:
                    st = fc.request_once(c.client[1], 1, fc.OP_GET_BALANCE, fc.oid_bytes(c.oid), b"", 1)[0]
                    st = fc.STATUS.get(st, st)
                except (OSError, RuntimeError):
                    st = "down"
                if not seen or seen[-1] != st:
                    seen.append(st)
                time.sleep(0.05)
            print("   node 1 on an empty directory: exit", c.server[1].poll(), "answers", seen, flush=True)
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)
