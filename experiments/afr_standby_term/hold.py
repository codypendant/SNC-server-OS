#!/usr/bin/env python3
"""Recovery from a conflict hold (exit 10, ha-hold) above term 0 (docs/AFR_STANDBY_TERM.md 7, case B).
Node 0 fails over to node 1 (term 1) and returns with --rejoin. Node 1 then loses its newest flush, a
deposit whose answer the client never read, and writes other records alone, so both copies hold
different records at the same LSN and node 1 holds. The operator keeps node 1's copy:

new_order  node 0 stopped, ha-hold removed, node 1 started with --resume-single-copy 1, and once it
           serves, node 0 started on an empty directory with --seed-from
old_order  the order of REPLICATION.md: node 0 started empty with --space-uuid, ha-hold removed, node 1
           started

Then node 1 is killed: is node 0 promoted, with every balance?
Usage: PYTHONPATH=<checkout>/tests hold.py BUILD_DIR [CASE ...]"""
import os
import signal
import socket
import struct
import sys
import time

import test_fail_closed as fc
import test_health as th
import test_proven as tp
from standby_term import failover_to, kill, standby, status, until

th.FAILOVER_MS = 5000


def deposit(pr, oid, n, timeout=1):
    """The answer, or None: the primary may log a write and not answer it."""
    try:
        return fc.request_once(pr.cli[1], 1, fc.OP_DEPOSIT, fc.oid_bytes(oid), struct.pack("<qQ", n, 1), timeout)[0]
    except OSError:
        return None


def start1(pr, *extra):
    pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[1] + list(extra))


def exits(pr, code):
    assert pr.nodes[1].p.wait(30) == code, f"exit {pr.nodes[1].p.poll()}, not {code}\n{pr.nodes[1].text()}"


def run(case):
    pr = th.Pair()
    try:
        ids = [fc.create_here(pr.cli[0]) for _ in range(5)]
        for oid in ids:
            assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        failover_to(pr, 1, 1)
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        assert pr.wait_ready(30, 1), pr.nodes[0].text()
        until("node 0 proven", lambda: status(pr, 0)["proven"] == "1")
        for oid in ids:
            assert fc.deposit(pr.cli[1], oid, 1) == fc.OK
        acked = {oid: fc.balance(pr.cli[1], oid)[1] for oid in ids}
        time.sleep(0.5)
        deposit(pr, ids[0], 7)  # its answer counts as never read: not acknowledged to the client
        time.sleep(0.5)
        pr.nodes[0].signal(signal.SIGSTOP)
        kill(pr.nodes[1])
        tp.zero_newest(f"{pr.work}/n1")
        start1(pr, "--resume-single-copy", "1")
        assert th.wait_port(pr.cli[1], 30, pr.nodes[1]), pr.nodes[1].text()
        assert pr.nodes[1].wait_for(r"witness: (granted|NOT READY recorded)", 30), pr.nodes[1].text()
        for _ in range(3):
            if deposit(pr, ids[0], 100) == fc.OK:
                acked[ids[0]] += 100
        kill(pr.nodes[1])
        pr.nodes[0].signal(signal.SIGCONT)
        start1(pr)
        exits(pr, 10)
        assert os.path.exists(f"{pr.work}/n1/ha-hold")
        start1(pr)
        exits(pr, 8)
        print(f"{case}: node 1 holds (exit 10, then 8); witnesses (version, term, node, degraded) = {pr.state()}")

        kill(pr.nodes[0])
        os.rename(f"{pr.work}/n0", f"{pr.work}/n0.aside")
        if case == "old_order":
            standby(pr, 0, "--space-uuid", pr.uuid)
            os.unlink(f"{pr.work}/n1/ha-hold")
            start1(pr)
        else:
            os.unlink(f"{pr.work}/n1/ha-hold")
            start1(pr, "--resume-single-copy", "1")
        if not pr.nodes[1].wait_for(r"^snc_server shards=", 30):
            return f"node 1 does not start: exit {pr.nodes[1].p.poll()}"
        if case == "new_order":
            standby(pr, 0, "--seed-from", f"pair-1@127.0.0.1:{pr.b + 80}")
        assert pr.wait_ready(60, 1), pr.nodes[1].text() + pr.nodes[0].text()
        time.sleep(3)
        have = {oid: fc.balance(pr.cli[1], oid)[1] for oid in ids}
        assert all(have[oid] >= acked[oid] for oid in ids), (have, acked)
        print(f"{case}: READY; node 1 {status(pr, 1)}; node 0 {status(pr, 0)}")
        kill(pr.nodes[1])
        t_end = time.time() + 10
        while time.time() < t_end and status(pr, 0)["role"] == "s":
            time.sleep(0.05)
        if status(pr, 0)["role"] == "s":
            return "never promoted"
        until("serving", lambda: status(pr, 0)["role"] in ("p", "n"))
        assert {oid: fc.balance(pr.cli[0], oid)[1] for oid in ids} == have
        return "promoted, every balance right"
    finally:
        for n in pr.nodes:
            if n:
                n.signal(signal.SIGCONT)
        pr.stop()


if __name__ == "__main__":
    for name in sys.argv[2:] or ("new_order", "old_order"):
        print(f"{name}: RESULT {run(name)}", flush=True)
