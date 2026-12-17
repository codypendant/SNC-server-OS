"""Slot-move copy time, plain vs TLS, in pairs on one machine
(docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md section 5): runs `test_s1 health`
plain then in TLS mode N times, and prints each pair's copy-ahead times and
ratio, the median and max ratio, and the runs that failed or passed 60 s.
Usage: kept_move_pairs.py BUILD [N]"""
import os
import re
import statistics
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def run(build, tls):
    env = dict(os.environ)
    if tls:
        env["SNC_TEST_TLS"] = "1"
        env["PYTHONPATH"] = os.path.join(ROOT, "tests", "tls_suite")
    p = subprocess.run([sys.executable, os.path.join(ROOT, "tests", "test_s1.py"), build, "health"], env=env,
                       capture_output=True, text=True, timeout=900)
    m = re.search(r"^health: copy ahead done at ([0-9.]+) s", p.stdout, re.M)
    return (float(m.group(1)) if m else None), p.returncode


def main():
    build = sys.argv[1]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 10
    ratios, bad = [], 0
    for i in range(n):
        (pt, prc), (tt, trc) = run(build, False), run(build, True)
        r = tt / pt if pt and tt else None
        bad += sum(1 for t, rc in ((pt, prc), (tt, trc)) if rc != 0 or t is None or t > 60)
        if r:
            ratios.append(r)
        print(f"pair {i + 1}: plain {pt} s (exit {prc}), tls {tt} s (exit {trc}), ratio "
              f"{r and round(r, 3)}", flush=True)
    print(f"pairs {len(ratios)}/{n}: median ratio {statistics.median(ratios):.3f}, max {max(ratios):.3f}, "
          f"failed or over 60 s: {bad}")


if __name__ == "__main__":
    main()
