"""S2: the session delete crosses replication and failover. One group: a
primary and a SYNC standby (tests/test_fail_closed.py Cluster, three
witnesses, placement v2, 2 shards per node). The client deletes its session
on the primary but does NOT resend there; the primary is SIGKILLed, the
standby is promoted (admin PROMOTE), and the resend goes to the new primary.

Guarantee at risk: AFR-G-21 across covered failover.
Cases: control (no delete) and attack (delete).
Usage: s2_session_failover.py [control|attack ...]; SNC_BUILD names the build."""
import os, sys, struct, time, tempfile, shutil
here = os.path.dirname(os.path.abspath(__file__))
build = os.environ.get("SNC_BUILD", "build")
sys.argv = [sys.argv[0], build] + sys.argv[1:]
sys.path.insert(0, os.environ.get("SNC_TESTS", os.path.join(here, "..", "..", "tests")))
import test_fail_closed as fc  # noqa: E402
sys.path.insert(0, here)
from duetlib import *  # noqa: E402

CID = 0x5EED0002

def owner_port(c, k, acct):
    """The client port of node k's shard that owns acct (a sequenced request
    elsewhere is refused E_NOT_OWNER)."""
    for p in (c.client[k], c.client[k] + 1):
        r = req(p, hdr(EXEC, OP_GET_BALANCE, target=acct))
        if r["status"] == 0 and not (r["flags"] & 0x2):  # not kRespForwarded
            return p
    raise RuntimeError("no owner shard answered")

def until_served(f, what, timeout=30):
    end = time.time() + timeout
    while True:
        r = f()
        if r["status"] not in (9, 11, 15, 18) or time.time() > end:
            return r
        time.sleep(0.1)

def case(name):
    work = tempfile.mkdtemp(prefix=f"duet-s2{name}-", dir="/tmp")
    c = fc.Cluster(work, groups=1, async_replica=False, v2=True)
    try:
        ids, _ = c.create(1, 1)
        acct = fc.oid_bytes(ids[0])
        P = owner_port(c, 1, acct)
        b0 = balance(P, acct)
        print(f"[{name}] account {acct.hex()} on node 1 port {P}, balance {b0}")
        r1 = seq_deposit(P, acct, CID, 1, 100)
        print(f"[{name}] seq=1 deposit 100 on primary: {sname(r1['status'])} balance={balance(P, acct)}")
        if name == "attack":
            st, sids = index_ids(c.client[1], 0x80000001, struct.pack("<Q", CID))
            print(f"[{name}] INDEX 0x80000001: {sname(st)} ids={[i.hex() for i in sids]}")
            if not sids:
                sids, _ = system_sweep(c.client[1])
                print(f"[{name}] INDEX refused; neighbour sweep (as PR #286's test) found {len(sids)} system object(s); deleting each")
                for t in sids:
                    d = req(c.client[1], hdr(DELETE, 0, target=t))
                    print(f"[{name}] DELETE {t.hex()}: {sname(d['status'])}")
            else:
                d = req(c.client[1], hdr(DELETE, 0, target=sids[0]))
                print(f"[{name}] DELETE session on primary: {sname(d['status'])} durable={bool(d['flags'] & 1)}")
        time.sleep(0.5)
        c.kill(1)
        c.promote(2)
        P2 = None
        end = time.time() + 30
        while P2 is None:
            try:
                P2 = owner_port(c, 2, acct)
            except Exception:
                if time.time() > end: raise
                time.sleep(0.2)
        r2 = until_served(lambda: seq_deposit(P2, acct, CID, 1, 100), "resend")
        b = balance(P2, acct)
        print(f"[{name}] resend seq=1 to promoted node 2: {sname(r2['status'])} replayed={bool(r2['flags'] & REPLAYED)} balance={b}")
        verdict(f"S2.{name}", f"after failover the resend is a replay: balance {b0 + 100}",
                f"{sname(r2['status'])} replayed={bool(r2['flags'] & REPLAYED)}, balance {b}", b == b0 + 100 and bool(r2['flags'] & REPLAYED))
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)

for n in (sys.argv[2:] or ["control", "attack"]):
    case(n)
