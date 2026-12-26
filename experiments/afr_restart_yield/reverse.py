#!/usr/bin/env python3
"""Reverse case (docs/AFR_D02_END_OF_LOG_DESIGN.md 5.3, B19): both nodes hold
flush N; the primary goes away for good; the standby crashes, loses its
newest flush (zeroed block), restarts and is promoted by the witnesses.

Sync pair + three witnesses (tests/test_health.py Pair). One account, eight
acknowledged deposits of 1 (1008), then one acknowledged CREATE (its ID is
the last write). SIGKILL node 0 (stays down), SIGKILL node 1, zero node 1's
newest flush block in the stream holding the most records (DAMAGE=1) or not
(0), restart node 1 as a standby, wait for the promotion, read the balance,
look the last created ID up, and create more accounts to see whether that ID
is minted again.
Usage: [SNC_BUILD=build] reverse.py [1|0]   (1 = damage, the default; 0 = clean control)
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


def zero_newest(d):
    best = None
    for s in sorted(glob.glob(f"{d}/wal/s*")):
        segs = sorted(x for x in os.listdir(s) if x.endswith(".wal"))
        if not segs:
            continue
        p = f"{s}/{segs[-1]}"
        b = open(p, "rb").read()
        nz = [i for i in range(1, len(b) // 4096) if any(b[i * 4096:(i + 1) * 4096])]
        if nz and (best is None or nz[-1] > best[1]):
            best = (p, nz[-1])
    p, blk = best
    with open(p, "r+b") as f:
        f.seek(blk * 4096)
        f.write(b"\0" * 4096)
        os.fsync(f.fileno())
    return p, blk


def create(port):
    return call_retry(port, lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(os.urandom(8).hex().encode())))


pr = th.Pair()
try:
    r = create(pr.cli[0])
    assert r["status"] == 0, r
    oid = r["id"]
    for _ in range(8):
        r = call_retry(pr.cli[0], lib.frame(lib.EXEC, lib.DEPOSIT, struct.pack("<qQ", 1, 0), target=oid))
        assert r["status"] == 0, r
    r = create(pr.cli[0])
    assert r["status"] == 0, r
    last_id = r["id"]
    acked = lib.balance(pr.cli[0], oid)
    print("acknowledged on node 0: balance", acked, "last created", last_id.hex(), "state", pr.state())
    pr.nodes[0].signal(signal.SIGKILL)
    pr.nodes[0].p.wait()
    pr.nodes[1].signal(signal.SIGKILL)
    pr.nodes[1].p.wait()
    if DAMAGE:
        print("zeroed newest flush block on node 1:", zero_newest(f"{pr.work}/n1"))
    pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1])
    assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
    promoted = pr.wait_promoted(th.FAILOVER_MS / 1000 + 20)
    print("promoted:", promoted, "state", pr.state())
    if promoted:
        r = call_retry(pr.cli[1], lib.frame(lib.EXEC, lib.GET_BALANCE, target=oid))
        bal = struct.unpack_from("<q", r["body"])[0] if r["status"] == 0 else None
        print("node 1 balance: status", r["status"], "balance", bal, "(acknowledged", acked, ")")
        r = call_retry(pr.cli[1], lib.frame(lib.EXEC, lib.GET_BALANCE, target=last_id))
        print("last acknowledged create on node 1: status", r["status"], "(0 = present)")
        reused = False
        statuses = {}
        for _ in range(200):
            r = create(pr.cli[1])
            statuses[r["status"]] = statuses.get(r["status"], 0) + 1
            if r["status"] == 0 and r["id"] == last_id:
                reused = True
                break
        print("create statuses on node 1 (status: count):", dict(sorted(statuses.items())))
        print("ID of the last acknowledged create minted again:", reused)
    for line in pr.nodes[1].text().splitlines():
        if any(w in line for w in ("promot", "refus", "storage", "missing", "reseed")):
            print("   n1:", line[:220])
finally:
    pr.stop()
