import subprocess, sys
B, BIN = sys.argv[1], sys.argv[2]
sys.argv = ["x", B + "/build", "none"]
sys.path.insert(0, B + "/tests")
import test_fail_closed as fc, test_health as th
pr = th.Pair(extra=("--standby-reads", "500"))
try:
    fc.create_here(pr.cli[0])
    for name, port in (("primary", pr.cli[0]), ("standby", pr.cli[1])):
        r = subprocess.run([BIN, str(port)], capture_output=True, text=True, timeout=30)
        print(name, r.stdout.strip())
finally:
    pr.stop()
