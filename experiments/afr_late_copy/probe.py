#!/usr/bin/env python3
"""python3 probe.py <checkout with build/>: what a primary and a standby with reads on answer to net::Client's probe (EXEC,
op 0, no target) and to a DELETE without a target, in two groups. The slot of the null target belongs to one of them."""
import sys, tempfile, shutil
B = sys.argv[1]
sys.argv = ["x", B + "/build", "none"]
sys.path.insert(0, B + "/tests")
import test_fail_closed as fc, test_health as th
NAME = {1: "E_NOT_FOUND", 3: "E_UNKNOWN_OP", 11: "E_STANDBY", 12: "E_STALE", 16: "E_MOVED"}
real = fc.subprocess.Popen


def popen(args, *a, **k):
    if args[0].endswith("snc_server"):
        args = args + ["--standby-reads", "500"]
    return real(args, *a, **k)


fc.subprocess.Popen = popen
work = tempfile.mkdtemp(prefix="snc-probe-")
c = fc.Cluster(work, async_replica=False)
try:
    for n in range(1, 5):
        for shard in (0, 1):
            said = [fc.request_once(c.client[n] + shard, kind, 0, bytes(16), b"", 5)[0] for kind in (1, 3)]
            print(f"group {(n - 1) // 2} {'primary' if n % 2 else 'standby'} shard {shard}: EXEC op 0",
                  NAME.get(said[0], said[0]), "| DELETE", NAME.get(said[1], said[1]))
finally:
    c.stop()
    shutil.rmtree(work)
