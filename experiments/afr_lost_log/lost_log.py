#!/usr/bin/env python3
"""A shard's WAL segments go missing while the server is down: what does snc_server do at the next start?

Usage: lost_log.py BUILD [ROUNDS]. Real processes, one node, 2 shards, durable writes, no witness pair.
"""
import glob
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

BUILD = os.path.abspath(sys.argv[1])
ROUNDS = int(sys.argv[2]) if len(sys.argv) > 2 else 3
EACH = 20  # accounts per shard and phase


def start(args):
    """The server and what it printed up to its start, or None and what it printed."""
    p = subprocess.Popen([f"{BUILD}/snc_server", *args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    out = ""
    for line in p.stdout:
        out += line
        if line.startswith("space uuid "):
            fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
            return p, out
    p.wait()
    return None, out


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
    ("control: nothing lost", lambda d: None),
    ("control: s001's oldest segment", lambda d: drop(d, 1, slice(0, 1))),
    ("s001's newest segment", lambda d: drop(d, 1, slice(-1, None))),
    ("s001's newest segment, only its name (.bak)", lambda d: os.rename(segments(d, 1)[-1], f"{d}/lost.bak")),
    ("all segments of s001", lambda d: drop(d, 1, slice(None))),
    ("the directory wal/s001", lambda d: shutil.rmtree(f"{d}/wal/s001")),
    ("the directory wal", lambda d: shutil.rmtree(f"{d}/wal")),
]

work = tempfile.mkdtemp(prefix="snc-lost-log-")
auth = witness_state.Authority(BUILD, work)
(port,), (admin,) = free_ports(1, 2), free_ports(1)
args = lambda d, *more: ["--shards", "2", "--port", str(port), "--admin-port", str(admin), "--data-dir", d,  # noqa: E731
                         *auth.args, *more]
bad = 0
try:
    for name, ckpt in [("no checkpoint after the writes", 0), ("a checkpoint after the first half of the writes", 1)]:
        base = f"{work}/base{ckpt}"
        ids = []
        for phase in range(2):
            # A checkpoint every second in the first phase, so it covers what that phase wrote.
            p, _ = start(args(base, *(["--checkpoint-s", "1"] if ckpt and phase == 0 else [])))
            ids += [(phase, s, fc.create_here(port + s)) for s in (0, 1) for _ in range(EACH)]
            if ckpt and phase == 0:
                done = lambda: int(dict(x.split("=", 1) for x in fc.ask(admin, "HEALTH").split())["ckpt_done"])  # noqa
                n = done()
                fc.wait(lambda: done() >= n + 2, "two checkpoints that began after the writes")
            stop(p, signal.SIGKILL)
        print(f"\n{name}: {len(ids)} accounts answered OK (DURABLE), then SIGKILL. s001 holds "
              f"{len(segments(base, 1))} segments")
        usual = None
        for what, lose in CASES:
            seen = set()
            for _ in range(ROUNDS):
                d = f"{work}/d"
                shutil.rmtree(d, ignore_errors=True)
                shutil.copytree(base, d)
                lose(d)
                p, out = start(args(d))
                if p is None:
                    seen.add(f"refuses: {out.strip().splitlines()[-1].replace(d, 'DIR')}")
                    continue
                lost = [(ph, s) for ph, s, i in ids if fc.balance(port + s, i)[0] == 1]
                kept = sum(fc.balance(port + s, i) == (fc.OK, 1000000) for _, s, i in ids)
                assert len(lost) + kept == len(ids)
                health = fc.ask(admin, "HEALTH")
                out += stop(p)
                # Beside the same start with nothing lost, numbers and the UUID aside.
                lines = {re.sub(r"\d+(\.\d+)?|[0-9a-f]{32}", "#", x) for x in [*out.splitlines(), f"HEALTH {health}"]}
                usual = usual or lines
                said = sorted(lines ^ usual)
                p, _ = start(args(d))  # the loss is permanent: nothing refuses later either
                again = sum(fc.balance(port + s, i)[0] == 1 for _, s, i in ids)
                stop(p)
                seen.add(f"starts ({health.split()[0]}), {len(lost)} of {len(ids)} answer E_NOT_FOUND "
                         f"(of the first half: {sum(ph == 0 for ph, _ in lost)}), after one more start "
                         f"{again}; printed or in HEALTH, beside the control: {said or 'nothing else'}")
            for r in sorted(seen):
                print(f"  {what}: {r}")
finally:
    auth.stop()
    shutil.rmtree(work, ignore_errors=True)
