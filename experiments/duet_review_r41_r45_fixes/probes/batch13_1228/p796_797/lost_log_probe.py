#!/usr/bin/env python3
"""Duet probe for #796 (AFR-R-64): the no-checkpoint cases of lost_log.py on either engine, plus
the --shards 1 start of a 2-shard directory (Duet's N1 on #775), plus raw HEALTH values beside the control.

Usage: lost_log_probe.py TESTS_DIR BUILD ROUNDS
"""
import glob
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.abspath(sys.argv[1]))
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

BUILD = os.path.abspath(sys.argv[2])
ROUNDS = int(sys.argv[3])
EACH = 20


def start(args):
    p = subprocess.Popen([f"{BUILD}/snc_server", *args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    out = ""
    for line in p.stdout:
        out += line
        if line.startswith("space uuid "):
            fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
            return p, out
    p.wait()
    return None, out + f"[exit {p.returncode}]"


def stop(p, sig=signal.SIGTERM):
    p.send_signal(sig)
    rest = p.stdout.read()
    p.wait()
    return rest


def segments(d, s):
    return sorted(glob.glob(f"{d}/wal/s{s:03}/*.wal"))


def drop(d, s, which):
    for f in segments(d, s)[which]:
        os.unlink(f)


CASES = [
    ("control: nothing lost", 2, lambda d: None),
    ("s001's newest segment", 2, lambda d: drop(d, 1, slice(-1, None))),
    ("all segments of s001", 2, lambda d: drop(d, 1, slice(None))),
    ("the directory wal/s001", 2, lambda d: shutil.rmtree(f"{d}/wal/s001")),
    ("the directory wal/s000", 2, lambda d: shutil.rmtree(f"{d}/wal/s000")),
    ("the directory wal", 2, lambda d: shutil.rmtree(f"{d}/wal")),
    ("--shards 1, nothing lost", 1, lambda d: None),
    ("--shards 1, all segments of s001", 1, lambda d: drop(d, 1, slice(None))),
    ("--shards 1, the directory wal/s001", 1, lambda d: shutil.rmtree(f"{d}/wal/s001")),
]

work = tempfile.mkdtemp(prefix="duet796-probe-", dir="/tmp/duet796")
auth = witness_state.Authority(BUILD, work)
(port,), (admin,) = free_ports(1, 2), free_ports(1)
args = lambda d, n: ["--shards", str(n), "--port", str(port), "--admin-port", str(admin), "--data-dir", d,  # noqa: E731
                     *auth.args]
try:
    base = f"{work}/base"
    ids = []
    for phase in range(2):
        p, o = start(args(base, 2))
        assert p, o
        ids += [(phase, s, fc.create_here(port + s)) for s in (0, 1) for _ in range(EACH)]
        stop(p, signal.SIGKILL)
    print(f"{len(ids)} accounts answered OK, SIGKILL; s000 {len(segments(base, 0))} segments, "
          f"s001 {len(segments(base, 1))} segments: {[os.path.basename(x) for x in segments(base, 1)]}")
    ctl_health = None
    for what, n, lose in CASES:
        seen = set()
        for _ in range(ROUNDS):
            d = f"{work}/d"
            shutil.rmtree(d, ignore_errors=True)
            shutil.copytree(base, d)
            lose(d)
            p, out = start(args(d, n))
            if p is None:
                seen.add("refuses: " + " | ".join(out.strip().splitlines()[-2:]).replace(d, "DIR"))
                continue
            st = [fc.balance(port, i)[0] for _, s, i in ids]  # through shard 0's port, which forwards
            nf = [(ph, s) for (ph, s, _), x in zip(ids, st) if x == fc.E_NOT_FOUND]
            other = sorted({x for x in st if x not in (fc.OK, fc.E_NOT_FOUND)})
            health = fc.ask(admin, "HEALTH")
            h = dict(x.split("=", 1) for x in health.split() if "=" in x)
            if ctl_health is None:
                ctl_health = h
            diff = {k: (ctl_health.get(k), v) for k, v in h.items() if ctl_health.get(k) != v}
            missing = sorted(set(ctl_health) - set(h))
            rest = stop(p)
            lines = [x for x in (out + rest).splitlines() if not x.startswith("space uuid")]
            seen.add(f"starts ({health.split()[0]}): E_NOT_FOUND {len(nf)} of {len(ids)} "
                     f"(shard0 {sum(s == 0 for _, s in nf)}, shard1 {sum(s == 1 for _, s in nf)}), other {other}; "
                     f"HEALTH keys missing {missing}; HEALTH values differing from control: {diff}; "
                     f"printed: {lines}")
        for r in sorted(seen):
            print(f"  {what}: {r}")
finally:
    auth.stop()
    shutil.rmtree(work, ignore_errors=True)
