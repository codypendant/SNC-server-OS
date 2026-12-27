#!/usr/bin/env python3
"""Operator restore when the standby is ahead and nobody is promoted
(docs/REPLICATION.md, "Restart yield and promotion proof", runbook; Duet's
build-go note).

Sync pair + three witnesses (tests/test_health.py Pair), failover 20 s.
case3: one account, eight acknowledged deposits, node 0 SIGKILLed and its
newest flush zeroed. Node 0 restarts and yields (exit 9: the standby is
ahead). Node 1 is then stopped before any failover, so the witnesses still
name node 0 primary at term 0 and nobody serves. The restore keeps node 1's
copy: node 0's directory is replaced by a copy of node 1's, its history file
deleted, node 0 started with --resume-single-copy 0, node 1 cleared and
reseeded with --seed-from. Then node 0 is killed: the witnesses promote
node 1, which must answer the acknowledged balance plus one deposit.
Usage: [SNC_BUILD=build] restore_b.py
"""
import os
import shutil
import signal
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.join(HERE, "..", "..")
os.environ.setdefault("SNC_BUILD", os.path.join(REPO, "build"))
sys.path.insert(0, os.path.join(REPO, "tests"))
_argv, sys.argv = sys.argv, sys.argv[:1] + [os.environ["SNC_BUILD"]]
import test_fail_closed as fc  # noqa: E402
import test_health as th  # noqa: E402
import test_proven as tp  # noqa: E402
sys.argv = _argv
th.FAILOVER_MS = 20000


def kill(p):
    p.signal(signal.SIGKILL)
    p.p.wait()


def server(args):
    return th.Proc([f"{th.BUILD}/snc_server"] + args)


pr = th.Pair(extra=tp.TIMEOUT0)
try:
    oid = fc.create_here(pr.cli[0])
    for _ in range(8):
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
    want = fc.balance(pr.cli[0], oid)[1]
    assert tp.wait_proven(pr, "1")
    kill(pr.nodes[0])
    tp.zero_newest(f"{pr.work}/n0")
    a = server(pr.args[0])
    rc = a.p.wait(timeout=60)
    print(f"node 0 restart: exit {rc}: {a.text().strip().splitlines()[-1]}")
    assert rc == 9, a.text()
    kill(pr.nodes[1])
    print("record after node 1 stopped (version, term, primary, degraded):", pr.state())

    shutil.rmtree(f"{pr.work}/n0")
    subprocess.run(["cp", "-a", "--reflink=never", f"{pr.work}/n1", f"{pr.work}/n0"], check=True)
    os.unlink(f"{pr.work}/n0/history")
    pr.nodes[0] = server(pr.args[0] + ["--resume-single-copy", "0"])
    assert th.wait_port(pr.cli[0], 60, pr.nodes[0]), pr.nodes[0].text()
    got = fc.balance(pr.cli[0], oid)[1]
    print(f"node 0 from node 1's copy: balance {got} (acknowledged {want})")
    assert got == want, (got, want)
    shutil.rmtree(f"{pr.work}/n1")
    pr.nodes[1] = server(["--standby", str(pr.b + 20)] + pr.args[1] + ["--seed-from", f"127.0.0.1:{pr.b + 70}"])
    assert pr.wait_ready(60), pr.state()
    assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
    assert pr.wait_ready(10), pr.state()
    kill(pr.nodes[0])
    assert pr.wait_promoted(60), (pr.state(), pr.nodes[1].text())
    got = fc.balance(pr.cli[1], oid)[1]
    print(f"node 1 reseeded, READY, node 0 killed, node 1 promoted: balance {got} (acknowledged {want + 1})")
    assert got == want + 1, (got, want + 1)
    print("RESULT: restore from the ahead standby's copy kept every acknowledged write")
finally:
    pr.stop()
