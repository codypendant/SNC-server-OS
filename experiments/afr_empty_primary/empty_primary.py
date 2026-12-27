#!/usr/bin/env python3
"""A group's primary restarted on an empty data directory (AFR-R-59,
docs/AFR_EMPTY_PRIMARY.md). Real processes: three witnesses, a two-group
--control cluster, sync pairs.

  empty      node 1 is killed, its directory moved away, and node 1 started
             with its usual command line. Prints what each node answers for
             an acknowledged account, then writes to node 1.
  putback    empty, then the old directory is put back: what became of the
             writes node 1 acknowledged while empty.
  rejoin     empty, with --rejoin on the command line.
  intact     control: the same restart on its own directory.
  rule       the proposed rule played by this script: it asks the witnesses
             (SLOT) before starting node 1 and does not start it when they
             have a record. Also asks before the first start ever.
  nowitness  empty, on a pair started without --witness.
  static     empty, on a witnessed pair started without --control.
  both       both nodes are killed (power loss) and restarted, node 1 empty.
  degraded   the standby is killed first and NOT READY recorded; then empty,
             and the standby comes back.
  reseed     both, then the operator does what node 1's log asks: the
             standby's directory is cleared and seeded from node 1.
  restore    both, with the rule: node 1 is not started; the operator's
             existing step 4 (docs/REPLICATION.md) from the standby's copy.

Usage: empty_primary.py BUILD_DIR FAILOVER_MS RUNS CASE [CASE ...]"""
import os
import shutil
import sys
import tempfile
import time

BUILD, FAILOVER_MS, RUNS, CASES = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4:]
sys.argv = [sys.argv[0], BUILD]
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests"))
import test_fail_closed as fc  # noqa: E402
from ports import free_ports  # noqa: E402


class Cluster(fc.Cluster):
    rejoin = False
    first_slot = None
    space = "0" * 32

    def start_witness(self, i):
        a = self.wargs[i]
        a[a.index("--failover-ms") + 1] = FAILOVER_MS
        super().start_witness(i)

    def start(self, k, standby_of=None, extra=(), bin_dir=None):
        if k == 1 and self.first_slot is None and self.how == "ha":
            self.first_slot = self.slot(1)  # its standby is up, no primary ever was
        extra = list(extra) + (["--seed-port", str(self.seed)] if k == 1 else [])
        if self.rejoin and standby_of is None:
            extra += ["--rejoin", f"{self.repl[k]},node-{self.peer(k)}@127.0.0.1:{self.admin[self.peer(k)]},"
                                  f"node-{self.peer(k)}@127.0.0.1:{self.seed}"]
        super().start(k, standby_of, extra, bin_dir)

    def slot(self, k):
        if self.space.strip("0") == "":
            r = self.ask(self.peer(k), "HEALTH") or ""
            self.space = dict(x.split("=", 1) for x in r.split() if "=" in x).get("uuid", self.space)
        got = [fc.ask(w, f"SLOT {self.space} 127.0.0.1:{self.admin[k]} {self.group_of(k)}") for w in self.wports]
        return got[0].split()[:6] if got[0] else None


def read(c, k, oid):
    try:
        st, _, _, body = fc.request_once(c.client[k], 1, fc.OP_GET_BALANCE, fc.oid_bytes(oid), b"", 1)
        return int.from_bytes(body[:8], "little", signed=True) if st == 0 else fc.STATUS.get(st, st)
    except (OSError, RuntimeError):
        return "down"


def settle(c, oid, seconds):
    """Every change in what the two nodes answer, and the last answers."""
    t0, last = time.time(), None
    while time.time() - t0 < seconds:
        now = (c.role(1), read(c, 1, oid), c.role(2), read(c, 2, oid))
        if now != last:
            print(f"    +{time.time() - t0:.2f}s node1 role={now[0]} {now[1]} | node2 role={now[2]} {now[3]}")
            last = now
        time.sleep(0.05)
    return last


def static():
    """Without --control an empty primary makes itself a new random space."""
    import test_health as th
    import test_backup_restore as br
    th.FAILOVER_MS = int(FAILOVER_MS)
    p = th.Pair()
    try:
        a = br.create(p.cli[0])
        assert p.wait_ready(30), p.state()
        p.nodes[0].stop()
        os.rename(f"{p.work}/n0", f"{p.work}/n0.away")
        p.nodes[0] = th.Proc([f"{BUILD}/snc_server"] + br.first_args(p))
        th.wait_port(p.adm[0], proc=p.nodes[0])
        time.sleep(1)
        seen = set()
        end = time.time() + 6 + int(FAILOVER_MS) / 1000
        while time.time() < end:
            for i in (0, 1):
                try:
                    st = fc.request_once(p.cli[i], 1, fc.OP_GET_BALANCE, a, b"", 1)[0]
                    seen.add((i, fc.STATUS.get(st, st)))
                except (OSError, RuntimeError):
                    pass
            time.sleep(0.05)
        print("    every answer seen (node, status):", sorted(seen, key=str), "| record", p.state())
        return "served" if (0, "E_NOT_FOUND") not in seen else "not served"
    finally:
        p.stop()


def run(case):
    if case == "static":
        return static()
    work = tempfile.mkdtemp(prefix="snc-empty-")
    Cluster.rejoin = case == "rejoin"
    Cluster.seed = free_ports(1)[0]
    c = Cluster(work, groups=2, ha=case != "nowitness", async_replica=False, v2=True)
    try:
        oid = fc.create_here(c.client[1])
        assert fc.deposit(c.client[1], oid, 500) == 0
        if case != "nowitness":
            fc.wait(lambda: fc.ha_state(c, 0)[2] is False, "READY recorded")
            print("    SLOT before the first start:", c.first_slot)
            c.slot(1)
        print("    acknowledged balance", fc.balance(c.client[1], oid)[1])
        if case == "degraded":
            c.kill(2)
            fc.wait(lambda: fc.ha_state(c, 0)[2] is True, "NOT READY recorded")
        c.kill(1)
        if case in ("both", "reseed", "restore"):
            c.kill(2)
            c.start(2, standby_of=1)
        if case != "intact":
            os.rename(f"{work}/n1", f"{work}/n1.away")
        if case in ("rule", "restore"):
            s = c.slot(1)
            print("    SLOT before the restart:", s)
            if s[2] == "-":
                c.start(1)
        else:
            c.start(1)
        if case == "degraded":
            c.start(2, standby_of=1)
        end = settle(c, oid, 6 + int(FAILOVER_MS) / 1000)
        if case == "reseed":
            c.kill(2)
            shutil.rmtree(f"{work}/n2")
            c.start(2, standby_of=1, extra=["--seed-from", f"node-1@127.0.0.1:{c.seed}"])
            fc.wait(lambda: fc.ha_state(c, 0)[2] is False, "READY again")
            c.kill(1)
            fc.wait(lambda: c.role(2) == "p", "node 2 promoted")
            end = settle(c, oid, 1)
        if case == "restore":
            c.kill(2)
            shutil.copytree(f"{work}/n2", f"{work}/n1")
            for f in ("history", "node"):  # step 4 names only history; with --control, node too
                if os.path.exists(f"{work}/n1/{f}"):
                    os.remove(f"{work}/n1/{f}")
            shutil.rmtree(f"{work}/n2")
            c.start(1, extra=["--resume-single-copy", str(fc.ha_state(c, 0)[1])])
            fc.wait(lambda: c.role(1) == "p", "node 1 serves the standby's copy")
            c.start(2, standby_of=1, extra=["--seed-from", f"node-1@127.0.0.1:{c.seed}"])
            fc.wait(lambda: fc.ha_state(c, 0)[2] is False, "READY again")
            end = settle(c, oid, 1)
        verdict = "not served" if 1000500 not in end else "served"
        if case in ("empty", "putback", "rejoin", "nowitness", "both", "degraded") and end[1] == "E_NOT_FOUND":
            try:
                new = fc.create_here(c.client[1])
                print("    the empty node acknowledged a create; balance", fc.balance(c.client[1], new)[1])
            except Exception as e:
                new = None
                print("    the empty node acknowledged no create:", type(e).__name__)
            if case == "putback" and new:
                c.kill(1)
                os.rename(f"{work}/n1", f"{work}/n1.empty")
                os.rename(f"{work}/n1.away", f"{work}/n1")
                c.start(1)
                fc.wait(lambda: read(c, 1, oid) == 1000500 or c.server[1].poll() is not None, "old directory back")
                print("    old directory back: old account", read(c, 1, oid), "| account acknowledged meanwhile",
                      read(c, 1, new), "| exit", c.server[1].poll())
        log = open(f"{work}/n1.log").read()
        print("    node 1 told the operator to reseed the standby:", "reseed it" in log)
        return verdict
    except BaseException:
        print(open(f"{work}/n1.log").read()[-1500:])
        raise
    finally:
        c.stop()
        shutil.rmtree(work)


for case in CASES:
    out = []
    for i in range(RUNS):
        print(f"{case} failover_ms={FAILOVER_MS} run {i + 1}")
        out.append(run(case))
        print("   ", out[-1], flush=True)
    print(f"== {case} failover_ms={FAILOVER_MS}: {', '.join(out)}", flush=True)
