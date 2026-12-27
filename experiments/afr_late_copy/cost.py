#!/usr/bin/env python3
"""python3 cost.py <old checkout with build/> <new one> [pairs]: the node's cost of the newest-connection check. One shard in
memory on core 0, the new checkout's net_bench --session on cores 2 and 3, old and new node in turn."""
import re, shutil, statistics, subprocess, sys, tempfile, time
old, new, pairs = sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 6
sys.path.insert(0, new + "/tests")
from witness_state import authority_id, lease_authority
PORT = 18400
work = tempfile.mkdtemp(prefix="snc-cost-")
W = subprocess.Popen(lease_authority(new + "/build", "18490", work + "/w"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
LEASES = ["--leases", "127.0.0.1:18490", "--lease-authority", authority_id(new + "/build", 18490)]


def rate(tree, reads):
    s = subprocess.Popen([tree + "/build/snc_server", "--shards", "1", "--cpus", "0", "--port", str(PORT), "--objects", "300000"] + LEASES,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        time.sleep(1)
        out = subprocess.run([new + "/build/net_bench", "--port", str(PORT), "--threads", "2", "--cpus", "2,3", "--objects", "100000",
                              "--seconds", "3", "--depth", "64", "--reads", str(reads), "--session"], capture_output=True, text=True)
        assert out.returncode == 0, out.stdout + out.stderr
        return int(re.search(r"\bops/s (\d+)", out.stdout)[1])
    finally:
        s.kill()
        s.wait()


try:
    for name, reads in (("deposits", 0), ("reads", 100)):
        got = [(rate(old, reads), rate(new, reads)) for _ in range(pairs)]
        print(name, "old -> new:", got, "median ratio", round(statistics.median(n / o for o, n in got), 3), flush=True)
finally:
    W.kill()
    W.wait()
    shutil.rmtree(work)
