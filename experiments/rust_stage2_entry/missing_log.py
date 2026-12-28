#!/usr/bin/env python3
"""Is a log segment gone because a checkpoint covered it, or is it lost?

Usage: missing_log.py BUILD [KILLS [SEED]]. Real snc_server processes, one node.

The rule tried here, from the files alone: the checkpoint that the superblock names lists each shard's stream and the
LSN its log is read from. Every one of these streams must have a segment that starts at or before that LSN. Reclaim
always leaves that segment (it deletes a segment only if the next one starts at or before that LSN).
"""
import glob
import os
import random
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

BUILD = os.path.abspath(sys.argv[1])
KILLS = int(sys.argv[2]) if len(sys.argv) > 2 else 40
rng = random.Random(int(sys.argv[3]) if len(sys.argv) > 3 else 7)


def segments(d, s):
    return sorted(glob.glob(f"{d}/wal/s{s:03}/*.wal"))


def rule(d):
    """What the rule finds missing, [] if nothing, None without a checkpoint."""
    slots = []
    for n in "ab":
        with open(f"{d}/superblock.{n}", "rb") as f:
            sb = f.read()
        slots += [struct.unpack_from("<Q24xQ", sb, at + 16) for at in (0, 4202496) if sb[at:at + 8] == b"SNCSUPR1"]
    ckpt = max(slots)[1]
    if ckpt == 0:
        return None
    with open(f"{d}/ckpt/{ckpt:016x}/manifest", "rb") as f:
        m = f.read()
    at = 8 + 2 + 8 + 16 + 2 + 4 + 2 + 2 * 4096
    count, = struct.unpack_from("<I", m, at)
    starts = struct.unpack_from(f"<{count}Q", m, at + 4)
    return [f"s{s:03} from {start}" for s, start in enumerate(starts)
            if not any(int(os.path.basename(f)[:16], 16) <= max(start, 1) for f in segments(d, s))]


class Server:
    def __init__(self, d, lease, shards=2, env=None, ckpt="1"):
        self.base, (self.admin,) = free_ports(8)[0], free_ports(1)
        self.p = subprocess.Popen(
            [f"{BUILD}/snc_server", "--shards", str(shards), "--port", str(self.base), "--admin-port", str(self.admin),
             "--data-dir", d, "--checkpoint-s", ckpt, *lease], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
            env=os.environ | (env or {}))
        self.out = ""
        self.up = False
        for line in self.p.stdout:
            self.out += line
            if line.startswith("space uuid "):
                self.up = True
                fc.wait(lambda: fc.ask(self.admin, "HEALTH", 1), "admin port")
                threading.Thread(target=self.p.stdout.read, daemon=True).start()
                break

    def objects(self):
        return int(dict(x.split("=") for x in fc.ask(self.admin, "AUDIT").split() if "=" in x).get("accounts", -1))

    def end(self, sig=signal.SIGKILL):
        self.p.send_signal(sig)
        self.p.wait()


def create(server, shards, stop, made):
    while not stop.is_set():
        for s in range(shards):
            try:
                made.append(fc.create_here(server.base + s))
            except (OSError, RuntimeError, struct.error):
                return


def alive(server, ids):
    """How many of the acknowledged accounts the server still has."""
    return sum(fc.balance(server.base, oid)[0] == fc.OK for oid in ids)


def main():
    work = tempfile.mkdtemp(prefix="snc-missing-")
    lib = f"{work}/cut_short.so"
    subprocess.run(["cc", "-shared", "-fPIC", "-o", lib, f"{HERE}/cut_short.c", "-ldl"], check=True)
    auth = witness_state.Authority(BUILD, work)
    try:
        d = f"{work}/d"
        seen = {"healthy": 0, "missing": 0, "no checkpoint yet": 0}
        made, shards, reclaimed, lost = [], 2, 0, 0
        for _ in range(KILLS):
            server = Server(d, auth.args, shards)
            assert server.up, server.out
            some = made if len(made) < 60 else rng.sample(made, 60)
            lost += len(some) - alive(server, some)
            stop = threading.Event()
            t = threading.Thread(target=create, args=(server, shards, stop, made))
            t.start()
            time.sleep(rng.uniform(0, 1.6))
            server.end()
            stop.set()
            t.join()
            r = rule(d)
            seen["no checkpoint yet" if r is None else "missing" if r else "healthy"] += 1
            reclaimed += r is not None and int(os.path.basename(segments(d, 0)[0])[:16], 16) > 1
            if rng.random() < 0.3:
                shards = rng.choice([1, 2, 4])
        print(f"{KILLS} kills, {len(made)} accounts acknowledged, of those looked up {lost} lost; rule: {seen}; "
              f"after {reclaimed} of them the log no longer began at LSN 1")

        # One node with a checkpoint, writes after it, a clean stop and another start's segment on top.
        base = f"{work}/base"
        server = Server(base, auth.args, 2, ckpt="0")
        ids = [fc.create_here(server.base + s) for s in (0, 1) for _ in range(20)]
        server.end(signal.SIGTERM)
        server = Server(base, auth.args, 2, ckpt="1")
        time.sleep(2.5)
        server.end(signal.SIGTERM)
        for _ in range(2):
            server = Server(base, auth.args, 2, ckpt="0")
            ids += [fc.create_here(server.base + s) for s in (0, 1) for _ in range(20)]
            server.end(signal.SIGTERM)
        print("base:", {s: [os.path.basename(f)[12:16] for f in segments(base, s)] for s in (0, 1)}, "accounts", len(ids))
        ids_base = ids
        drop = lambda s, which: lambda d: [os.unlink(f) for f in segments(d, s)[which]]  # noqa: E731
        for name, damage, n in [
                ("nothing", lambda d: None, 2),
                ("nothing, start with 4 shards", lambda d: None, 4),
                ("all of s001's segments", drop(1, slice(None)), 2),
                ("s001's oldest (it holds the start LSN)", drop(1, slice(0, 1)), 2),
                ("all of s001 but its newest", drop(1, slice(0, -1)), 2),
                ("directory s001", lambda d: shutil.rmtree(f"{d}/wal/s001"), 2),
                ("directory s001, start with 1 shard", lambda d: shutil.rmtree(f"{d}/wal/s001"), 1),
                ("directory wal", lambda d: shutil.rmtree(f"{d}/wal"), 2),
                ("s001's newest", drop(1, slice(-1, None)), 2),
                ("s001's two newest", drop(1, slice(-2, None)), 2)]:
            d = f"{work}/case"
            shutil.copytree(base, d)
            damage(d)
            r = rule(d)
            server = Server(d, auth.args, n, ckpt="0")
            got = f"starts, {len(ids) - alive(server, ids)} of {len(ids)} lost" if server.up else "refuses"
            server.end()
            print(f"  gone: {name:40} snc_server: {got:28} rule: {'refuses, ' + ', '.join(r) if r else 'starts'}")
            shutil.rmtree(d)

        # A crash between the removal of a segment and its successor of the same name.
        d = f"{work}/window"
        server = Server(d, auth.args, 1, ckpt="0")
        ids = [fc.create_here(server.base) for _ in range(20)]
        server.end(signal.SIGTERM)
        server = Server(d, auth.args, 1, ckpt="1")
        time.sleep(2.5)
        server.end(signal.SIGTERM)
        before = os.path.basename(segments(d, 0)[-1])
        crashed = Server(d, auth.args, 1, {"LD_PRELOAD": lib, "CUT": "unlink"}, ckpt="0")
        crashed.p.wait()
        left, r = len(segments(d, 0)), rule(d)
        zero = f"{work}/zero"
        shutil.copytree(d, zero)
        with open(f"{zero}/wal/s000/{before}", "wb") as f:
            f.truncate(64 << 20)
        server = Server(d, auth.args, 1, ckpt="0")
        print(f"start cut short after unlink (exit {crashed.p.returncode}): {left} segments left, rule: "
              f"{'refuses' if r else 'starts'}; snc_server then starts={server.up}, "
              f"{len(ids) - alive(server, ids)} of {len(ids)} lost")
        server.end()
        r = rule(zero)
        server = Server(zero, auth.args, 1, ckpt="0")
        print(f"the same with an empty successor of that name in place: rule: {'refuses' if r else 'starts'}; "
              f"snc_server starts={server.up}, {len(ids) - alive(server, ids)} of {len(ids)} lost")
        server.end()

        # A start with another shard count, cut short: with fewer, after its checkpoint counts and before the old
        # streams are gone; with more, before its checkpoint.
        for new, at in ((4, "part"), (1, "unlink")):
            cut = f"{work}/cut{new}"
            shutil.copytree(base, cut)
            crashed = Server(cut, auth.args, new, {"LD_PRELOAD": lib, "CUT": at}, ckpt="0")
            crashed.p.wait()
            print(f"2 shards to {new}, cut short at {at} (exit {crashed.p.returncode}): "
                  f"{[len(segments(cut, s)) for s in range(4)]} segments, rule: {'refuses' if rule(cut) else 'starts'}")
            for n in (1, 2, 4):
                d = f"{work}/again"
                shutil.copytree(cut, d)
                server = Server(d, auth.args, n, ckpt="0")
                got = f"starts, {len(ids_base) - alive(server, ids_base)} of {len(ids_base)} lost" if server.up else \
                    "refuses: " + server.out.strip().splitlines()[-1].replace(d, "DIR")
                server.end()
                print(f"  then with {n}: {got}")
                shutil.rmtree(d)
        shutil.rmtree(f"{cut}/wal/s001")
        server = Server(cut, auth.args, 1, ckpt="0")
        print(f"  the leftover s001 removed by hand, then with 1: starts={server.up}, "
              f"{len(ids_base) - alive(server, ids_base)} of {len(ids_base)} lost")
        server.end()

        # A first start cut short before its checkpoint; the next start serves.
        d = f"{work}/first"
        crashed = Server(d, auth.args, 2, {"LD_PRELOAD": lib, "CUT": "part"}, ckpt="0")
        crashed.p.wait()
        server = Server(d, auth.args, 2, ckpt="0")
        ids = [fc.create_here(server.base + s) for s in (0, 1) for _ in range(20)]
        server.end(signal.SIGTERM)
        print(f"first start cut short before its checkpoint (exit {crashed.p.returncode}), next start: starts={server.up}, "
              f"{len(ids)} accounts acknowledged, checkpoint on record: {rule(d) is not None}")
        shutil.rmtree(f"{d}/wal/s001")
        server = Server(d, auth.args, 1, ckpt="0")
        print(f"  directory s001 gone, start with 1 shard: starts={server.up}, "
              f"{len(ids) - alive(server, ids)} of {len(ids)} lost, checkpoint on record: {rule(d) is not None}")
        server.end()
    finally:
        auth.stop()
        shutil.rmtree(work)


if __name__ == "__main__":
    main()
