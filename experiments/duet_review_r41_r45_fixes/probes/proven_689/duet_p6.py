#!/usr/bin/env python3
"""Standby proof (docs/AFR_RESTART_YIELD_BUILD_PLAN.md slice S1), sync pair
plus witnesses (test_health.Pair), STATUS proven= on node 1:
p1  a caught-up pair, idle or not, reports proven=1 (T1, T2);
p3  node 1 restarted without its newest flush block, the primary's catch-up
    reads held (DEBUG CATCHUP-STALL): the link is live and pings flow, yet
    node 1 stays proven=0 until it has caught up (T1, T3);
p4  node 0 killed: with its link gone node 1 keeps proven=1; once
    promoted it is a primary and reports proven=0 (T4);
p5  a Hello of the previous wire version is refused by name (T5).
Usage: test_proven.py BUILD_DIR [TEST ...]"""
import os
import signal
import socket
import struct
import sys
import time

import test_fail_closed as fc
import test_health as th

TIMEOUT0 = ("--replica-timeout-ms", "0", "--replica-retain-mib", "0")


def proven(pr):
    return th.fields(th.ask(pr.adm[1], "STATUS", 2)[0]).get("proven")


def wait_proven(pr, want, timeout=20):
    t_end = time.time() + timeout
    while time.time() < t_end:
        if proven(pr) == want:
            return True
        time.sleep(0.05)
    return False


def zero_newest(d):
    """Zeroes the newest nonzero 4 KiB block of node 1's WAL (its newest flush)."""
    best = None
    for s in sorted(os.listdir(f"{d}/wal")):
        segs = sorted(x for x in os.listdir(f"{d}/wal/{s}") if x.endswith(".wal"))
        if not segs:
            continue
        p = f"{d}/wal/{s}/{segs[-1]}"
        b = open(p, "rb").read()
        nz = [i for i in range(1, len(b) // 4096) if any(b[i * 4096:(i + 1) * 4096])]
        if nz and (best is None or nz[-1] > best[1]):
            best = (p, nz[-1])
    with open(best[0], "r+b") as f:
        f.seek(best[1] * 4096)
        f.write(b"\0" * 4096)
        os.fsync(f.fileno())


def writes(pr, n=8):
    oid = fc.create_here(pr.cli[0])
    for _ in range(n):
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK


def p1():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        assert wait_proven(pr, "1"), th.ask(pr.adm[1], "STATUS")[0]
        writes(pr)
        assert wait_proven(pr, "1")
        print("p1: caught-up pair proven=1, idle and after writes")
    finally:
        pr.stop()


def p3():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        writes(pr)
        assert wait_proven(pr, "1")
        assert th.ask(pr.adm[0], "DEBUG CATCHUP-STALL 1")[0] == "OK"
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        zero_newest(f"{pr.work}/n1")
        pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1])
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        t_end = time.time() + 20
        while th.fields(th.ask(pr.adm[1], "STATUS", 2)[0]).get("live") != "2":
            assert time.time() < t_end, th.ask(pr.adm[1], "STATUS")[0]
            time.sleep(0.05)
        t_end = time.time() + 2  # eight ping periods on a live link
        while time.time() < t_end:
            assert proven(pr) == "0", "proven while catch-up was held\n" + pr.nodes[0].text()
            time.sleep(0.05)
        assert th.ask(pr.adm[0], "DEBUG CATCHUP-STALL 0")[0] == "OK"
        assert wait_proven(pr, "1"), pr.nodes[0].text()
        print("p3: restarted standby without its newest flush: proven=0 on a live link while held, 1 once caught up")
    finally:
        pr.stop()


def p4():
    failover, th.FAILOVER_MS = th.FAILOVER_MS, 5000  # room to read node 1 before its promotion
    try:
        pr = th.Pair(extra=TIMEOUT0)
    finally:
        th.FAILOVER_MS = failover
    try:
        writes(pr)
        assert wait_proven(pr, "1")
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        t_end = time.time() + 4
        while th.fields(th.ask(pr.adm[1], "STATUS", 2)[0]).get("live") != "0":
            assert time.time() < t_end
            time.sleep(0.02)
        f = th.fields(th.ask(pr.adm[1], "STATUS", 2)[0])
        assert f.get("role") == "s" and f.get("proven") == "1", f
        assert pr.wait_promoted(30), pr.state()
        assert proven(pr) == "0"
        print("p4: link lost keeps proven=1; promoted node 1 reports proven=0")
    finally:
        pr.stop()


def p5():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        h = struct.pack("<8s16sHHIQ16sQ", b"SNCREPL5", bytes.fromhex(pr.uuid), 0, 2, 0, 0, b"\0" * 16, 0)
        with socket.create_connection(("127.0.0.1", pr.b + 20), 5) as c:
            c.settimeout(5)
            c.sendall(h)
            a = b""
            while len(a) < 32:
                x = c.recv(32 - len(a))
                if not x:
                    break
                a += x
        assert len(a) == 32 and a[:8] == b"SNCREPL6" and struct.unpack_from("<I", a, 8)[0] != 0, a
        assert pr.nodes[1].wait_for(r"another replication version", 10), pr.nodes[1].text()
        assert proven(pr) == "1"
        print("p5: a SNCREPL5 Hello is refused by name")
    finally:
        pr.stop()



def p6():
    """DUET: after a failover, the rejoined old primary (now standby of the
    promoted node at term 1) must become proven under the new primary."""
    pr = th.Pair(extra=TIMEOUT0)
    try:
        writes(pr)
        assert wait_proven(pr, "1")
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        assert pr.wait_promoted(30), pr.state()
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        assert pr.nodes[0].wait_for(r"standby, listening", 60), pr.nodes[0].text()
        t_end = time.time() + 30
        f = {}
        while time.time() < t_end:
            f = th.fields(th.ask(pr.adm[0], "STATUS", 2)[0])
            if f.get("proven") == "1":
                break
            time.sleep(0.1)
        print("p6 node0 STATUS:", f)
        print("p6 node1 STATUS:", th.fields(th.ask(pr.adm[1], "STATUS", 2)[0]))
        assert f.get("proven") == "1", f
        print("p6: rejoined old primary is proven under the new primary")
    finally:
        pr.stop()

TESTS = {"p6": p6, "p1": p1, "p3": p3, "p4": p4, "p5": p5}
for name in th.ONLY or TESTS:
    TESTS[name]()
