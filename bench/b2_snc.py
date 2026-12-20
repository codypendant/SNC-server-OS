#!/usr/bin/env python3
"""SNC for B2 (bench/b2.py): snc_server in Profile A (bench/pilot_plan.json, every checkpoint flag, as
bench/pilot.py runs it) with 8 shards on $DLW_MNT/data, then net_bench with the given arguments and
--ack-log DIR/acks. The server log is DIR/server.log; the exit status is net_bench's.

  b2_snc.py DIR NET_BENCH_ARG...
  b2_snc.py --identity FREEZE   the engine, CMakeLists.txt, net_bench and resp_bench unchanged since the
                                freeze commit, a clean checkout, and the hashes of what runs; exit 1 otherwise
"""
import hashlib
import json
import os
import random
import socket
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "bench"))
import pilot  # noqa: E402

BUILD, SHARDS = os.path.join(ROOT, "build"), 8
FROZEN = ("src", "include", "tools", "CMakeLists.txt", "bench/net_bench.cpp", "bench/resp_bench.cpp", ":(glob)bench/*.h")


def sha(p):
    with open(p, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def git(*a):
    p = subprocess.run(["git", "-C", ROOT, *a], capture_output=True, text=True)
    if p.returncode:
        raise RuntimeError(f"git {' '.join(a)}: exit {p.returncode}: {p.stderr.strip()}")
    return p.stdout


def identity(freeze):
    try:
        plan = json.load(open(os.path.join(ROOT, "bench/pilot_plan.json")))
        changed = git("diff", "--name-only", "--end-of-options", f"{freeze}^{{commit}}", "HEAD", "--", *FROZEN).split()
        dirty = git("status", "--porcelain").strip()
        build = subprocess.run(["cmake", "--build", BUILD, "--target", "snc_server", "net_bench"], capture_output=True,
                               text=True)
        if build.returncode:
            raise RuntimeError(f"build: exit {build.returncode}: {build.stdout[-500:]}{build.stderr[-500:]}")
        out = {"commit": git("rev-parse", "HEAD").strip(), "freeze": freeze, "changed since freeze": changed,
               "dirty": bool(dirty), "profile A": pilot.checkpoint_args(plan["profiles"]["A"]["checkpoint"]),
               **{f"{b} sha256": sha(os.path.join(BUILD, b)) for b in ("snc_server", "net_bench")},
               **{f: sha(os.path.join(ROOT, f)) for f in ("bench/b2.py", "bench/b2_snc.py", "bench/pilot_plan.json")}}
    except (OSError, ValueError, KeyError, RuntimeError) as e:
        print(json.dumps({"identity": "failed", "why": str(e)}))
        return 1
    print(json.dumps(out, indent=1))
    return 1 if changed or dirty else 0


def up(port, proc, timeout=120):
    end = time.time() + timeout
    while time.time() < end and proc.poll() is None:
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            return True
        except OSError:
            time.sleep(0.05)
    return False


def main():
    if sys.argv[1] == "--identity":
        return identity(sys.argv[2])
    d, bench = sys.argv[1], sys.argv[2:]
    plan = json.load(open(os.path.join(ROOT, "bench/pilot_plan.json")))
    objects = int(bench[bench.index("--objects") + 1]) + 1024
    port = random.randrange(20000, 32000, 16)
    srv = pilot.server_args(plan, "A", BUILD, SHARDS, port, objects, None, os.path.join(os.environ["DLW_MNT"], "data"))
    srv += os.environ.get("SNC_SERVER_ARGS", "").split()
    with open(os.path.join(d, "server.log"), "a") as log:
        proc = subprocess.Popen(srv, stdout=log, stderr=log)
        try:
            if not all(up(port + i, proc) for i in range(SHARDS)):
                print("snc_server did not start", file=sys.stderr)
                return 2
            return subprocess.run([f"{BUILD}/net_bench", "--port", str(port), "--ack-log", os.path.join(d, "acks"),
                                   *bench]).returncode
        finally:
            proc.terminate()
            proc.wait()


if __name__ == "__main__":
    sys.exit(main())
