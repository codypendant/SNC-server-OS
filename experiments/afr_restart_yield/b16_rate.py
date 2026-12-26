#!/usr/bin/env python3
"""B16 frequency (exploratory): how often does a SIGKILL of a primary under
load, with no storage fault, leave its in-sync standby ahead? Sync pair +
witnesses (tests/test_health.py Pair, Load), failover 20 s, SIGKILL node 0
after 2 s of an all-write net_bench (2 threads, depth 16), restart it with its own arguments, and look for the
"records this primary does not" line. Usage: [SNC_BUILD=build] b16_rate.py [runs]
"""
import os, signal, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.join(HERE, "..", "..")
os.environ.setdefault("SNC_BUILD", os.path.join(REPO, "build"))
RUNS = int(sys.argv[1]) if len(sys.argv) > 1 else 10
sys.path.insert(0, os.path.join(REPO, "tests"))
_argv, sys.argv = sys.argv, sys.argv[:1] + [os.environ["SNC_BUILD"]]
import test_health as th  # noqa: E402
sys.argv = _argv
th.FAILOVER_MS = 20000
ahead = 0
for k in range(RUNS):
    pr = th.Pair()
    try:
        import subprocess
        nb = subprocess.Popen([f"{th.BUILD}/net_bench", "--port", str(pr.to0_cli), "--threads", "2", "--objects", "1000",
                               "--seconds", "30", "--route", "owner", "--reads", "0", "--depth", "16"],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(2.0)
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        nb.kill()
        nb.wait()
        acked = "n/a"
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        assert th.wait_port(pr.adm[0], 60, pr.nodes[0]), pr.nodes[0].text()
        time.sleep(5)
        hit = "records this primary does not" in pr.nodes[0].text()
        ahead += hit
        print(f"run {k + 1}: acked {acked}, standby ahead after restart: {hit}", flush=True)
    finally:
        pr.stop()
print(f"b16: standby ahead in {ahead}/{RUNS} kill-and-restart runs with no storage fault")
