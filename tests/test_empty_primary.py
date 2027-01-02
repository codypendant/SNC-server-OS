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
  early     the witnesses do not know the new group's primary yet (ED-7): it
            answers no client, also after a crash and without a majority, and
            serves once they have recorded it
  move      no slot moves into a group that is not on record
  twice     both nodes found the new group; the one the record does not name
            answers no client

Usage: test_empty_primary.py BUILD_DIR [CASE ...]"""
import os
import shutil
import struct
import sys
import tempfile
import time

ONLY = sys.argv[2:]
sys.argv = sys.argv[:2]
import test_fail_closed as fc  # noqa: E402
import test_health as th  # noqa: E402
from ports import free_ports  # noqa: E402

SLOW = "60000"  # no promotion during the case


class Cluster(fc.Cluster):
    failover_ms = SLOW
    primary_first = False
    hidden = 0  # this node's admin port reaches the witnesses only through a proxy, cut at first

    def __init__(self, work, groups=1):
        self.seed = dict(zip(range(1, 2 * groups + 1), free_ports(2 * groups)))
        self.watch = free_ports(1)[0]
        self.proxy = None
        super().__init__(work, groups=groups, ha=True, async_replica=False, v2=True)

    def start_witness(self, i):
        a = self.wargs[i]
        a[a.index("--failover-ms") + 1] = self.failover_ms
        if self.hidden:
            if not self.proxy:
                self.proxy = th.Proxy(self.watch, self.admin[self.hidden])
                self.proxy.cut()
            to = f"node-{self.hidden}@127.0.0.1:"
            a[:] = [x.replace(f"{to}{self.admin[self.hidden]}", f"{to}{self.watch}") for x in a]
        super().start_witness(i)

    def start(self, k, standby_of=None, extra=(), bin_dir=None):
        if k == self.hidden:
            extra = [*extra, "--admin-endpoint", f"127.0.0.1:{self.watch}"]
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
    c.control_down()
    c.failover_ms = "3000"
    c.control_up()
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


def create(c, k):
    args = struct.pack("<qQBB6s64s96s", 1000000, 1, 1, 1, b"", b"e", b"n")
    st = fc.request_once(c.client[k], 2, fc.ACCOUNT, b"\0" * 16, args, 3)[0]
    return fc.STATUS.get(st, st)


def read(c, k):
    """The status of a read of an account that was never made."""
    try:
        return fc.STATUS[fc.request_once(c.client[k], 1, fc.OP_GET_BALANCE, b"\1" * 16, b"", 3)[0]]
    except OSError:
        return "down"


def silent(c, k, seconds=1.5):
    """Node k is up and linked to its standby (so it holds its lease), and answers no client."""
    fc.wait(lambda: "live=2" in (c.ask(k, "STATUS") or ""), f"node {k} linked")
    time.sleep(0.5)
    refuses(c, k, seconds)


def refuses(c, k, seconds):
    end = time.time() + seconds
    while time.time() < end:
        got = {create(c, k), read(c, k)}
        assert got == {"E_STALE"}, got
        time.sleep(0.02)
    assert "achievable=wait" in c.ask(k, "STATUS"), c.ask(k, "STATUS")


def early(c):
    silent(c, 1)
    assert fc.ha_state(c, 0) is None, fc.ha_state(c, 0)
    c.kill(1)
    c.start(1)  # its directory has a superblock now
    fc.wait(lambda: c.role(1) in ("p", "n"), "restarted in the window")
    silent(c, 1)
    for i in (1, 2):
        c.witness[i].kill()
        c.witness[i].wait()
    c.proxy.heal()
    silent(c, 1)
    for i in (1, 2):
        c.start_witness(i)
    fc.wait(lambda: create(c, 1) == "OK", "serves once recorded")
    assert fc.ha_state(c, 0)[3] == 0, fc.ha_state(c, 0)
    served(c, 1, accounts(c, 1))
    c.ready()
    c.kill(1)
    c.empty(1)
    c.refused(1, 12)


def move(c):
    oid = fc.create_here(c.client[1])
    slot = next(s for s in range(2048) if c.info(1, s)["live_count"])
    out, err = c.ctl("move", slot, 1)
    assert "not recorded this group's primary" in out + err, out + err
    assert c.info(3, slot)["serving"] == 0, c.info(3, slot)
    c.proxy.heal()
    fc.wait(lambda: create(c, 3) == "OK", "serves once recorded")
    out, err = c.ctl("move", slot, 1)
    assert fc.balance(c.client[3], oid) == (fc.OK, 1000000), out + err


def twice(c):
    c.kill(2)
    c.empty(2)
    c.start(2)
    fc.wait(lambda: read(c, 2) == "E_NOT_FOUND", "node 2 recorded and serving")
    assert fc.ha_state(c, 0)[3] == 1, fc.ha_state(c, 0)
    refuses(c, 1, 3)


CASES = {"both": both, "degraded": degraded, "rejoin": rejoin, "peer": peer, "nomaj": nomaj, "found": found,
         "early": early, "move": move, "twice": twice}

for name in ONLY or CASES:
    work = tempfile.mkdtemp(prefix="snc-emptyp-")
    Cluster.failover_ms = "3000" if name == "peer" else SLOW
    Cluster.primary_first = name == "found"
    Cluster.hidden = {"early": 1, "move": 3, "twice": 1}.get(name, 0)
    c = Cluster(work, groups=2 if name == "move" else 1)
    try:
        CASES[name](c)
        print(f"{name}: OK", flush=True)
    except BaseException:
        for f in sorted(os.listdir(work)):
            if f.endswith(".log"):
                print(f"-- {f}\n" + open(f"{work}/{f}").read()[-2500:], flush=True)
        raise
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)
