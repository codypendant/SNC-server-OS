#!/usr/bin/env python3
"""AFR-R-59 (docs/AFR_EMPTY_PRIMARY.md): under --control and --witness, a
primary whose data directory is empty starts only if the witnesses have no
primary on record for its group.

  both      both nodes restart, node 1 empty: exit 12, no engine files; the
            runbook's restore then serves every acknowledged write
  degraded  NOT READY on record, node 1 empty: exit 12
  rejoin    node 1 empty with --rejoin: exit 12; once the standby is
            promoted it rejoins, and a second failover keeps every write
  peer      the record names the other node: exit 6 without --rejoin; node 2,
            named at term 1 and empty, exits 12 (not 7, whose advice is FORCE)
  nomaj     no witness majority: exit 5
  found     a new group starts with its primary first

Usage: test_empty_primary.py BUILD_DIR [CASE ...]"""
import os
import shutil
import sys
import tempfile

ONLY = sys.argv[2:]
sys.argv = sys.argv[:2]
import test_fail_closed as fc  # noqa: E402
from ports import free_ports  # noqa: E402

SLOW = "60000"  # no promotion during the case


class Cluster(fc.Cluster):
    failover_ms = SLOW
    primary_first = False

    def __init__(self, work):
        self.seed = dict(zip((1, 2), free_ports(2)))
        super().__init__(work, groups=1, ha=True, async_replica=False, v2=True)

    def start_witness(self, i):
        a = self.wargs[i]
        a[a.index("--failover-ms") + 1] = self.failover_ms
        super().start_witness(i)

    def start(self, k, standby_of=None, extra=(), bin_dir=None):
        if self.primary_first:
            self.primary_first = False
            super().start(1, None, ["--seed-port", str(self.seed[1])])
            fc.wait(lambda: self.role(1) in ("p", "n"), "primary up before its standby")
        if not (k == 1 and self.server.get(1) and self.server[1].poll() is None):
            super().start(k, standby_of, ["--seed-port", str(self.seed[k])] + list(extra), bin_dir)

    def rejoin(self, k):
        q = self.peer(k)
        return ["--rejoin", f"{self.repl[k]},node-{q}@127.0.0.1:{self.admin[q]},node-{q}@127.0.0.1:{self.seed[q]}"]

    def ready(self):
        fc.wait(lambda: (fc.ha_state(self, 0) or (0, 0, True))[2] is False, "READY", timeout=30)

    def empty(self, k):
        os.rename(f"{self.work}/n{k}", f"{self.work}/n{k}.lost")

    def refused(self, k, status, extra=()):
        """Node k does not start, says why, and leaves no engine file."""
        log = f"{self.work}/n{k}.log"
        at = os.path.getsize(log)
        self.start(k, extra=extra)
        rc = self.server[k].wait(timeout=40)
        with open(log) as f:
            f.seek(at)
            text = f.read()
        assert rc == status, (rc, text)
        left = set(os.listdir(f"{self.work}/n{k}")) - {"node", "placement"}
        assert not left, left
        if status == 12:
            assert "do not clear or reseed" in text and "FORCE" not in text, text
        return text


def accounts(c, k, n=20):
    ids = [fc.create_here(c.client[k]) for _ in range(n)]
    assert all(fc.deposit(c.client[k], i, 500) == fc.OK for i in ids)
    return ids


def served(c, k, ids, amount=1000500):
    got = [fc.balance(c.client[k], i) for i in ids]
    assert got == [(fc.OK, amount)] * len(ids), got


def both(c):
    ids = accounts(c, 1)
    c.ready()
    c.kill(1)
    c.kill(2)
    c.start(2, standby_of=1)
    fc.wait(lambda: c.role(2) == "s", "standby back")
    c.empty(1)
    c.refused(1, 12)
    c.refused(1, 12, ["--resume-single-copy", "0"])
    # docs/REPLICATION.md, runbook step 4.
    c.kill(2)
    shutil.rmtree(f"{c.work}/n1")
    shutil.copytree(f"{c.work}/n2", f"{c.work}/n1")
    for f in ("history", "node"):
        if os.path.exists(f"{c.work}/n1/{f}"):
            os.remove(f"{c.work}/n1/{f}")
    c.start(1, extra=["--resume-single-copy", "0"])
    fc.wait(lambda: c.role(1) == "p" and fc.balance(c.client[1], ids[0])[0] == fc.OK, "restored primary serves")
    served(c, 1, ids)
    c.empty(2)
    c.start(2, standby_of=1, extra=["--seed-from", f"node-1@127.0.0.1:{c.seed[1]}"])
    c.ready()


def degraded(c):
    accounts(c, 1, 1)
    c.ready()
    c.kill(2)
    fc.wait(lambda: fc.ha_state(c, 0)[2] is True, "NOT READY")
    c.kill(1)
    c.empty(1)
    c.refused(1, 12)


def rejoin(c):
    ids = accounts(c, 1)
    c.ready()
    c.kill(1)
    c.empty(1)
    c.refused(1, 12, c.rejoin(1))
    c.failover(1, 2)
    fc.wait(lambda: fc.balance(c.client[2], ids[0])[0] == fc.OK, "promoted standby serves")
    served(c, 2, ids)
    c.start(1, extra=c.rejoin(1))
    fc.wait(lambda: c.role(1) == "s", "node 1 rejoined from an empty directory")
    c.ready()
    assert all(fc.deposit(c.client[2], i, 1) == fc.OK for i in ids)
    c.ready()
    c.kill(2)
    c.failover(2, 1)
    fc.wait(lambda: fc.balance(c.client[1], ids[0])[0] == fc.OK, "node 1 serves again")
    served(c, 1, ids, 1000501)


def peer(c):
    accounts(c, 1, 1)
    c.ready()
    c.kill(1)
    c.failover(1, 2)
    c.empty(1)
    c.refused(1, 6)
    c.kill(2)
    c.empty(2)
    c.refused(2, 12)
    c.refused(2, 12, c.rejoin(2))


def nomaj(c):
    accounts(c, 1, 1)
    c.ready()
    c.kill(1)
    c.empty(1)
    dead = free_ports(2)
    one = f"127.0.0.1:{c.wports[0]}"
    c.refused(1, 5, ["--witness", f"{one},127.0.0.1:{dead[0]},127.0.0.1:{dead[1]}"])


def found(c):
    served(c, 1, accounts(c, 1))
    c.ready()


CASES = {"both": both, "degraded": degraded, "rejoin": rejoin, "peer": peer, "nomaj": nomaj, "found": found}

for name in ONLY or CASES:
    work = tempfile.mkdtemp(prefix="snc-emptyp-")
    Cluster.failover_ms = "3000" if name in ("rejoin", "peer") else SLOW
    Cluster.primary_first = name == "found"
    c = Cluster(work)
    try:
        CASES[name](c)
        print(f"{name}: OK", flush=True)
    except BaseException:
        for k in (1, 2):
            print(f"-- n{k}.log\n" + open(f"{work}/n{k}.log").read()[-2500:], flush=True)
        raise
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)
