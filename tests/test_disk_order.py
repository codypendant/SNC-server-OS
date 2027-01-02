#!/usr/bin/env python3
"""In which order a server's first start, and its start as a standby, change their directory: what a power cut may leave.

Usage: test_disk_order.py BUILD [CASE...]
"""
import os
import shutil
import subprocess
import sys
import tempfile

import test_fail_closed as fc
import test_primary_link as pl
import test_standby_link as sl
import witness_state
from ports import free_ports

BUILD = sys.argv[1]
HERE = os.path.dirname(os.path.abspath(__file__))


class Watched:
    """What the servers started in it do to their files: (what, path), in the order it was done."""

    def __init__(self, work, name):
        self.file, lib = f"{work}/{name}", f"{work}/disk_order.so"
        if not os.path.exists(lib):
            subprocess.run(["cc", "-shared", "-fPIC", "-o", lib, f"{HERE}/disk_order.c", "-ldl"], check=True)
        self.env = {"LD_PRELOAD": lib, "ORDER": self.file}

    def __enter__(self):
        os.environ.update(self.env)

    def __exit__(self, *_):
        for k in self.env:
            del os.environ[k]

    def steps(self):
        return [tuple(line.split(" ", 1)) for line in open(self.file).read().splitlines()]


def first(steps, what, path, since=0):
    found = [i for i, s in enumerate(steps) if i >= since and s == (what, path)]
    assert found, (what, path, steps)
    return found[0]


def dirs_are_safe(steps, at_least):
    """Each directory is synced into its parent before anything is made or synced in it."""
    made = [(i, path) for i, (what, path) in enumerate(steps) if what == "mkdir"]
    names = {path for _, path in steps}
    for i, path in made:
        # The shards of a C++ server make wal/ side by side, and a cluster's node (tools/control.h) never syncs its own.
        if not pl.rust() and (path.endswith("/wal") or f"{path}/placement" in names):
            continue
        synced = first(steps, "sync", os.path.dirname(path), i)
        early = [s for s in steps[i + 1:synced] if s[1].startswith(path + "/")]
        assert not early, (path, early)
    assert at_least <= {path for _, path in made}, made


def role_first(steps, d):
    assert first(steps, "rename", f"{d}/role") < first(steps, "sync", f"{d}/superblock.a"), steps


def primary(work, auth):
    port = free_ports(1)[0]
    p = pl.Primary(work, auth, *pl.ALONE, "--seed-port", str(port), shards=2)
    p.seeds = port
    return p


def case_primary(work, auth):
    """A new primary: every new directory is synced into its parent before it is used, and the role is there before a superblock."""
    with (w := Watched(work, "order")):
        p = primary(f"{work}/a/b", auth)
    steps, d = w.steps(), p.dir
    dirs_are_safe(steps, {d, f"{d}/wal", f"{d}/wal/s000", f"{d}/wal/s001", f"{d}/ckpt"})
    role_first(steps, d)
    return p


def case_standby(work, auth):
    """The same of a new standby, empty or seeded."""
    p = primary(f"{work}/a/b", auth)
    for name, extra in ("empty", []), ("seeded", ["--seed-from", f"127.0.0.1:{p.seeds}"]):
        os.mkdir(f"{work}/{name}")
        with (w := Watched(work, f"order-{name}")):
            n = sl.Standby(f"{work}/{name}", auth, *extra, "--space-uuid", p.status()["uuid"], shards=2)
        steps, d = w.steps(), f"{work}/{name}/d"
        dirs_are_safe(steps, {d, f"{d}/wal", f"{d}/wal/s000", f"{d}/wal/s001"})
        role_first(steps, d)
        if extra:
            assert first(steps, "rename", f"{d}/role") < first(steps, "mkdir", f"{d}/ckpt"), steps
        n.kill()
    return p


def case_cluster(work, auth):
    """The same of a node of a cluster, which keeps the map there first."""
    with (w := Watched(work, "order")):
        c = fc.Cluster(work)
    try:
        steps = w.steps()
        for k in sorted(c.server):
            d = f"{work}/n{k}"
            own = [s for s in steps if s[1] in (work, d) or s[1].startswith(f"{d}/")]
            assert first(own, "mkdir", d) < first(own, "rename", f"{d}/placement"), own
            dirs_are_safe(own, {d, f"{d}/wal", f"{d}/wal/s000"})
            role_first(own, d)
    finally:
        c.stop()


def case_returns(work, auth):
    """A primary's directory started as a standby's: what was proven to the primary is surely gone before the role says so
    (R-RL-2, T11)."""
    n = sl.Standby(work, auth)
    assert n.connect()[1] == (0, 1)
    sl.promoted(n)
    n.kill()
    with (w := Watched(work, "order")):
        n.start()
    steps, d = w.steps(), f"{work}/d"
    gone = first(steps, "unlink", f"{d}/lease_authority")
    role = first(steps, "rename", f"{d}/role")
    assert gone < first(steps, "sync", d, gone) < role < first(steps, "sync", d, role), steps
    return n


def main():
    for name in sys.argv[2:] or [k[5:] for k in globals() if k.startswith("case_")]:
        case = globals()[f"case_{name}"]
        work = tempfile.mkdtemp(prefix="snc-order-")
        os.makedirs(f"{work}/a/b")
        auth = witness_state.Authority(BUILD, work)
        try:
            n = fc.in_time(case, work, auth)
            assert n is None or n.proc.poll() is None, n.text()
            print(f"{name}: {' '.join(case.__doc__.split())}", flush=True)
        finally:
            auth.stop()
            for n in (*pl.nodes, *sl.nodes):
                n.kill()
            shutil.rmtree(work)


if __name__ == "__main__":
    main()
