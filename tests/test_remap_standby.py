#!/usr/bin/env python3
"""AFR-R-59, a standby after a shard-count change, sync pair plus witnesses
(test_health.Pair, 2 shards, 20 acknowledged deposits; both nodes stopped,
node 0 restarted alone with another --shards):
r4   (grow to 4) and
r1   (shrink to 1): node 0 restarts again with that count and still holds
     every balance; node 1, cleared and started with that count but without
     --seed-from, is told to reseed on every shard and never proven; seeded
     (after node 0 restarts, as a lost link stays down), the pair is READY and after a failover node 1 holds every balance;
rdir node 1 restarted on its own directory with --shards 4: refused, the
     directory unchanged.
Usage: test_remap_standby.py BUILD_DIR [TEST ...]"""
import os
import shutil
import signal
import sys

import test_fail_closed as fc
import test_health as th


def kill(node):
    node.signal(signal.SIGKILL)
    node.p.wait()


def deposited(pr):
    ids = [fc.create_here(pr.cli[0]) for _ in range(20)]
    for oid in ids:
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
    return ids, [fc.balance(pr.cli[0], oid) for oid in ids]


def alone(pr, shards):
    """Both nodes stopped; node 0 back alone with `shards` shards."""
    kill(pr.nodes[1])
    restart0(pr, shards)


def restart0(pr, shards):
    kill(pr.nodes[0])
    pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0] + ["--resume-single-copy", "0", "--shards", shards])
    assert pr.nodes[0].wait_for(r"^snc_server shards=", 30), pr.nodes[0].text()  # recovered; the port opens earlier


def standby(pr, *extra):
    return th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1] + list(extra))


def remapped(shards):
    def run():
        pr = th.Pair()
        try:
            ids, want = deposited(pr)
            alone(pr, shards)
            restart0(pr, shards)
            assert "shard count changed" not in pr.nodes[0].text(), pr.nodes[0].text()
            assert [fc.balance(pr.cli[0], oid) for oid in ids] == want

            shutil.rmtree(f"{pr.work}/n1")
            pr.nodes[1] = standby(pr, "--shards", shards)
            for s in range(int(shards)):
                assert pr.nodes[0].wait_for(rf"standby shard {s} needs WAL records no longer on disk: reseed it", 30), (
                    pr.nodes[0].text())
            assert th.fields(th.ask(pr.adm[1], "STATUS", 2)[0]).get("proven") == "0"
            assert not pr.wait_ready(1), pr.state()

            # A lost standby's link stays down until the primary restarts (docs/REPLICATION.md).
            kill(pr.nodes[1])
            restart0(pr, shards)
            shutil.rmtree(f"{pr.work}/n1")
            pr.nodes[1] = standby(pr, "--shards", shards, "--seed-from", f"pair-0@127.0.0.1:{pr.b + 70}")
            assert pr.wait_ready(30), f"{pr.state()}\n" + pr.nodes[0].text()
            kill(pr.nodes[0])
            assert pr.wait_promoted(30), pr.nodes[1].text()
            assert [fc.balance(pr.cli[1], oid) for oid in ids] == want
            print(f"r{shards}: unseeded standby told to reseed on {shards} shards; seeded, every balance survives a "
                  "failover")
        finally:
            pr.stop()
    return run


def listing(d):
    out = {}
    for root, _, files in os.walk(d):
        for f in files:
            st = os.stat(os.path.join(root, f))
            out[os.path.join(root, f)] = (st.st_size, st.st_mode, st.st_mtime_ns)
    return out


def rdir():
    pr = th.Pair()
    try:
        deposited(pr)
        kill(pr.nodes[1])
        before = listing(f"{pr.work}/n1")
        p = standby(pr, "--shards", "4")
        try:
            assert p.wait_for("a standby is never remapped", 30), p.text()
            assert p.p.wait(10) != 0, p.text()
        finally:
            p.stop()
        assert listing(f"{pr.work}/n1") == before
        print("rdir: a standby directory started with another shard count is refused, unchanged")
    finally:
        pr.stop()


TESTS = {"r4": remapped("4"), "r1": remapped("1"), "rdir": rdir}

if __name__ == "__main__":
    for name in th.ONLY or TESTS:
        TESTS[name]()
    sys.exit(0)
