#!/usr/bin/env python3
"""Lease blocks from first start (docs/AFR_LEASE_BLOCKS_FIRST_START.md section 9), real processes,
one snc_witness as the lease authority of a single node (LB-3):

  t2   snc_server, in memory or on a data directory, with no lease source or no --lease-authority:
       exit 2, nothing written (LB-T2)
  t3   an in-memory node: an ID acknowledged before a restart is not found after it, and the new
       create's ID differs (LB-T3)
  t2b  the witness re-created (a new identity, again from 2^32): an ID re-read from it is accepted and
       mints an earlier run's ID again (residual B-17); the pinned ID is refused, and the refused
       start consumed one block (LB-T2b, LB-5)
  t6   a data directory whose witness was re-created: refused with its pinned ID, every file
       unchanged, one block consumed (LB-T6)

Usage: test_lease_blocks.py BUILD_DIR [case ...]
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_fail_closed as fc  # noqa: E402
import test_startup_errors as se  # noqa: E402
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
ONLY = sys.argv[2:]
NEEDS = "needs a lease authority"


class Witness:
    """One snc_witness on `state`: a new identity when the file does not exist."""

    def __init__(self, work, port, state):
        self.log = open(f"{work}/witness.log", "a")
        self.p = subprocess.Popen(witness_state.lease_authority(BUILD, str(port), state), stdout=self.log,
                                  stderr=subprocess.STDOUT)
        self.id = witness_state.authority_id(BUILD, port)

    def stop(self):
        self.p.kill()
        self.p.wait()
        self.log.close()


class Node:
    def __init__(self, port, admin, leases, ident, data=None):
        args = [se.SERVER, "--shards", "1", "--objects", "1000", "--port", str(port), "--admin-port", str(admin),
                "--leases", f"127.0.0.1:{leases}", "--lease-authority", ident]
        self.p = subprocess.Popen(args + (["--data-dir", data] if data else []), stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, text=True)
        self.port, self.admin = port, admin

    def up(self):
        fc.wait(lambda: self.p.poll() is not None or fc.ask(self.admin, "HEALTH", 1), "node up or exited")
        assert self.p.poll() is None, self.p.communicate()[0]
        return self

    def block(self):
        lo, hi = re.search(r" leases=(\d+)-(\d+)", fc.ask(self.admin, "HEALTH")).groups()
        return int(lo), int(hi)

    def refused(self, why):
        out = self.p.communicate(timeout=60)[0]
        assert self.p.returncode not in (None, 0) and why in out, (self.p.returncode, out)
        return out

    def stop(self):
        if self.p.poll() is None:
            self.p.terminate()
        self.p.communicate(timeout=60)


def t2(work):
    leases, port = free_ports(2)
    d = f"{work}/d"
    for data in ([], ["--data-dir", d]):
        for extra in ([], ["--leases", f"127.0.0.1:{leases}"], ["--lease-authority", "1"]):
            se.refused(["--shards", "1", "--port", str(port)] + data + extra, NEEDS)
            assert not os.path.exists(d), os.listdir(d)
    w = Witness(work, leases, f"{work}/w.state")
    try:
        se.run(["--shards", "1", "--port", str(port), "--data-dir", d, "--leases", f"127.0.0.1:{leases}",
                "--lease-authority", w.id])
        before = se.listing(d)
        for extra in ([], ["--leases", f"127.0.0.1:{leases}"], ["--lease-authority", w.id]):
            se.refused(["--shards", "1", "--port", str(port), "--data-dir", d] + extra, NEEDS)
            assert se.listing(d) == before
    finally:
        w.stop()
    print("t2: no lease source or no --lease-authority, in memory or on a new or existing directory: exit 2, "
          "nothing written")


def t3(work):
    leases, port, admin = free_ports(3)
    w = Witness(work, leases, f"{work}/w.state")
    try:
        n = Node(port, admin, leases, w.id).up()
        a = fc.create_here(port)
        assert fc.balance(port, a) == (fc.OK, 1000000)
        n.stop()
        n = Node(port, admin, leases, w.id).up()
        assert fc.balance(port, a) == (fc.E_NOT_FOUND, None), fc.balance(port, a)
        b = fc.create_here(port)
        assert b != a
        n.stop()
    finally:
        w.stop()
    print(f"t3: in memory, {a} acknowledged before the restart is not found after it; the next create is {b}")


def recreated(work, w, leases):
    """The witness's state lost and the witness started again on a new file: a new identity."""
    w.stop()
    os.unlink(f"{work}/w.state")
    w2 = Witness(work, leases, f"{work}/w.state")
    assert w2.id != w.id
    return w2


def t2b(work, fresh_dirs=False):
    leases, port, admin = free_ports(3)
    w = Witness(work, leases, f"{work}/w.state")
    pinned = w.id
    dirs = iter(f"{work}/d{k}" for k in range(4)) if fresh_dirs else iter(lambda: None, 0)
    try:
        n = Node(port, admin, leases, pinned, next(dirs)).up()
        first = n.block()
        a = fc.create_here(port)
        n.stop()
        w = recreated(work, w, leases)
        # (ii) the ID read again from the new witness: accepted, the same block, the same ID again.
        n = Node(port, admin, leases, w.id, next(dirs)).up()
        assert n.block() == first, (n.block(), first)
        again = fc.create_here(port)
        assert again == a, (again, a)
        n.stop()
        w = recreated(work, w, leases)
        # (i) the ID pinned at the first start: refused, and the refused start took a block.
        out = Node(port, admin, leases, pinned, next(dirs)).refused("not the one this cluster names")
        n = Node(port, admin, leases, w.id, next(dirs)).up()
        assert n.block() == (first[1], 2 * first[1] - first[0]), (n.block(), first)
        n.stop()
    finally:
        w.stop()
    print(f"t2b{'_dir' if fresh_dirs else ''}: {'a fresh directory each start' if fresh_dirs else 'in memory'}: "
          f"re-read ID: block {first} again and ID {a} minted twice (residual B-17); pinned ID refused "
          f"({out.strip().splitlines()[-1][:80]}), one block consumed")


def t6(work):
    leases, port, admin = free_ports(3)
    d = f"{work}/d"
    w = Witness(work, leases, f"{work}/w.state")
    pinned = w.id
    try:
        n = Node(port, admin, leases, pinned, d).up()
        ids = [fc.create_here(port) for _ in range(8)]
        n.stop()
        w = recreated(work, w, leases)
        before = se.listing(d)
        out = Node(port, admin, leases, pinned, d).refused("not the one this cluster names")
        assert se.listing(d) == before
        n = Node(port, admin, leases, w.id).up()
        lo, hi = n.block()
        assert lo == 2**32 + 65536 and hi == lo + 65536, (lo, hi)
        n.stop()
    finally:
        w.stop()
    print(f"t6: a directory with {len(ids)} acknowledged objects, its witness re-created: refused with the pinned "
          f"ID ({out.strip().splitlines()[-1][:80]}), every file unchanged, the new witness's first block consumed")


CASES = {"t2": t2, "t3": t3, "t2b": t2b, "t2b_dir": lambda work: t2b(work, True), "t6": t6}


def main():
    for name in ONLY or list(CASES):
        work = tempfile.mkdtemp(prefix=f"snc-lb-{name}-")
        try:
            CASES[name](work)
        finally:
            shutil.rmtree(work, ignore_errors=True)
    print("test_lease_blocks: ok")


if __name__ == "__main__":
    main()
