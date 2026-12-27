"""Throughput of two builds, interleaved, every shard pinned as each tool does by default.
Usage: cost.py BASE_BUILD NEW_BUILD [REPS]"""
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tests"))
import witness_state  # noqa: E402

BUILDS = {"main": sys.argv[1], "fix": sys.argv[2]}
REPS = int(sys.argv[3]) if len(sys.argv) > 3 else 5
PORT = 21500


def rate(cmd):
    out = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    m = re.search(r"ops/s\s+([\d.]+)", out.stdout) or re.search(r"([\d.]+) ops/s", out.stdout)
    assert out.returncode == 0 and m, out.stdout + out.stderr
    return float(m[1])


def in_process(build, remote, transfer):
    return rate([f"{build}/snc_bench", "--shards", "4", "--objects", "200000", "--seconds", "1.5", "--reads", "50",
                 "--remote", str(remote), "--transfer", str(transfer), "--depth", "128"])


def tcp(build, route, transfer):
    d = tempfile.mkdtemp(prefix="snc-cost-")
    procs = []
    try:
        procs.append(subprocess.Popen(witness_state.lease_authority(build, PORT + 9, f"{d}/la.state"),
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
        aid = witness_state.authority_id(build, PORT + 9)
        log = open(f"{d}/log", "w")
        procs.append(subprocess.Popen([f"{build}/snc_server", "--port", str(PORT), "--shards", "2", "--objects", "100000",
                                       "--leases", f"127.0.0.1:{PORT + 9}", "--lease-authority", aid],
                                      stdout=log, stderr=log))
        time.sleep(1)
        return rate([f"{build}/net_bench", "--port", str(PORT), "--threads", "2", "--objects", "50000", "--seconds", "1.5",
                     "--depth", "64", "--reads", "50", "--transfer", str(transfer), "--route", route])
    finally:
        for p in reversed(procs):
            p.kill()
            p.wait()
        shutil.rmtree(d, ignore_errors=True)


POINTS = [("in process, own shard only, no transfers", in_process, 0, 0),
          ("in process, own shard only, 10% transfers", in_process, 0, 10),
          ("in process, all forwarded, no transfers", in_process, 100, 0),
          ("in process, all forwarded, 10% transfers", in_process, 100, 10),
          ("TCP, sent to the owner, 10% transfers", tcp, "owner", 10),
          ("TCP, sent to any shard, 10% transfers", tcp, "any", 10)]
for name, f, a, b in POINTS:
    got = {k: [] for k in BUILDS}
    for i in range(REPS):
        for k in (list(BUILDS) if i % 2 == 0 else list(BUILDS)[::-1]):
            got[k].append(f(BUILDS[k], a, b) / 1e6)
    med = {k: statistics.median(v) for k, v in got.items()}
    print(f"{name}: " + ", ".join(f"{k} {med[k]:.3f} ({min(v):.3f}-{max(v):.3f})" for k, v in got.items()) +
          f" M ops/s, {100 * (med['fix'] / med['main'] - 1):+.1f}%", flush=True)
