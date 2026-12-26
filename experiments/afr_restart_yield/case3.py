#!/usr/bin/env python3
"""Replicated case 3 (docs/AFR_D02_END_OF_LOG_DESIGN.md 8, "Evidence for rule PY").

Sync pair + three witnesses (tests/test_health.py Pair), failover 20 s so the
restart beats it. Create one account on node 0, eight acknowledged deposits
of 1 (balance 1008 acknowledged), SIGKILL node 0, zero the newest flush's
block(s) in the account stream's newest segment (DAMAGE=1) or leave it (0),
restart node 0 with its own arguments, then read the balance wherever a
primary answers.
Usage: [SNC_BUILD=build] case3.py [1|0]   (1 = damage, the default; 0 = clean control)
"""
import glob
import os
import signal
import struct
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.join(HERE, "..", "..")
os.environ.setdefault("SNC_BUILD", os.path.join(REPO, "build"))
DAMAGE = len(sys.argv) < 2 or sys.argv[1] == "1"
sys.path.insert(0, os.path.join(REPO, "tests"))
sys.path.insert(0, os.path.join(REPO, "experiments", "afr_r41_r45"))
_argv, sys.argv = sys.argv, sys.argv[:1] + [os.environ["SNC_BUILD"]]
import test_health as th  # noqa: E402
sys.argv = _argv
th.FAILOVER_MS = 20000
import lib  # noqa: E402

E_STALE = 12


def call_retry(port, f, t=15):
    t_end = time.time() + t
    while True:
        try:
            r = lib.call(port, f)
        except OSError:
            r = {"status": -1}
        if r["status"] not in (E_STALE, -1) or time.time() > t_end:
            return r
        time.sleep(0.05)


def newest_flush_zero(d):
    best = None
    for s in sorted(glob.glob(f"{d}/wal/s*")):
        segs = sorted(x for x in os.listdir(s) if x.endswith(".wal"))
        if not segs:
            continue
        p = f"{s}/{segs[-1]}"
        b = open(p, "rb").read()
        nz = [i for i in range(1, len(b) // 4096) if any(b[i * 4096:(i + 1) * 4096])]
        if nz and (best is None or len(nz) > best[1]):
            best = (p, len(nz), nz[-1])
    p, _, blk = best
    with open(p, "r+b") as f:
        f.seek(blk * 4096)
        f.write(b"\0" * 4096)
        os.fsync(f.fileno())
    return p, blk


pr = th.Pair()
try:
    r = lib.call(pr.cli[0], lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(os.urandom(8).hex().encode())))
    assert r["status"] == 0, r
    oid = r["id"]
    for _ in range(8):
        r = call_retry(pr.cli[0], lib.frame(lib.EXEC, lib.DEPOSIT, struct.pack("<qQ", 1, 0), target=oid))
        assert r["status"] == 0, r
    acked = lib.balance(pr.cli[0], oid)
    print("acknowledged balance on node 0:", acked, "state", pr.state())
    pr.nodes[0].signal(signal.SIGKILL)
    pr.nodes[0].p.wait()
    if DAMAGE:
        print("zeroed newest flush block:", newest_flush_zero(f"{pr.work}/n0"))
    pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
    assert th.wait_port(pr.adm[0], 60, pr.nodes[0]), pr.nodes[0].text()
    time.sleep(4)
    roles = [th.fields(th.ask(a, "HEALTH", 1)[0]).get("role") for a in pr.adm]
    print("roles after restart (node0, node1):", roles, "witness state", pr.state())
    for k in (0, 1):
        if roles[k] in ("p", "n"):
            r = call_retry(pr.cli[k], lib.frame(lib.EXEC, lib.DEPOSIT, struct.pack("<qQ", 1, 0), target=oid))
            print(f"node {k}: deposit 1 after restart -> status {r['status']}; balance now",
                  lib.balance(pr.cli[k], oid), "(expected", acked + 1, "if nothing acknowledged was lost)")
    print("witness state", pr.state())
    for k in (0, 1):
        t = pr.nodes[k].text()
        print(f"-- node {k} log lines of interest:")
        for line in t.splitlines():
            if any(w in line for w in ("reseed", "diverg", "records this primary", "LOST", "degrad", "alone", "promot", "refus")):
                print("   ", line[:220])
finally:
    pr.stop()
