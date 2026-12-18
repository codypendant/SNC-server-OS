"""Slot-move copy time, plain vs TLS, in pairs on one machine
(docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md section 5). Runs `test_s1 health`
plain then in TLS mode N times, both with SNC_TRACE=1, and prints per run the
copy-ahead time, STAGE p50/p99, KEEP handshakes, the witness rounds of
PLACEMENT SYNC by verb and connection, and descriptor peaks per program; then
the median and max paired TLS/plain ratio. Exits 0 only if every run passed
under 60 s and the max ratio is at most 1.5 (the gate).
Usage: kept_move_pairs.py BUILD [N]"""
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
import threading
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GATE = 1.5


def fd_peaks(parent, stop, peaks):
    while not stop.is_set():
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                with open(f"/proc/{pid}/stat") as f:
                    st = f.read()
                if int(st[st.rindex(")") + 2:].split()[1]) != parent:
                    continue
                comm = st[st.index("(") + 1:st.rindex(")")]
                peaks[comm] = max(peaks.get(comm, 0), len(os.listdir(f"/proc/{pid}/fd")))
            except (OSError, ValueError):
                pass
        time.sleep(0.1)


def run(build, tls):
    env = {k: v for k, v in os.environ.items() if k not in ("SNC_TEST_TLS", "PYTHONPATH")}
    env["SNC_TRACE"] = "1"
    if tls:
        env["SNC_TEST_TLS"] = "1"
        env["PYTHONPATH"] = os.path.join(ROOT, "tests", "tls_suite")
    with tempfile.NamedTemporaryFile(prefix="snc-kmp-", suffix=".json") as st:
        env["SNC_S1_STATS"] = st.name
        p = subprocess.Popen([sys.executable, os.path.join(ROOT, "tests", "test_s1.py"), build, "health"], env=env,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        stop, peaks = threading.Event(), {}
        th = threading.Thread(target=fd_peaks, args=(p.pid, stop, peaks), daemon=True)
        th.start()
        out = p.communicate(timeout=900)[0]
        stop.set()
        th.join()
        try:
            stats = json.load(open(st.name))
        except ValueError:
            stats = {}
    m = re.search(r"^health: copy ahead done at ([0-9.]+) s", out, re.M)
    copy = float(m.group(1)) if m else None
    return {"copy_s": copy, "exit": p.returncode, "ok": p.returncode == 0 and copy is not None and copy <= 60,
            **stats, "fd_peak": peaks}


def main():
    build = sys.argv[1]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 10
    ratios, bad = [], 0
    for i in range(n):
        plain, tls = run(build, False), run(build, True)
        bad += (not plain["ok"]) + (not tls["ok"])
        r = tls["copy_s"] / plain["copy_s"] if plain["copy_s"] and tls["copy_s"] else None
        if r is not None:
            ratios.append(r)
        print(f"pair {i + 1}: ratio {r}\n  plain {json.dumps(plain)}\n  tls   {json.dumps(tls)}", flush=True)
    complete = len(ratios) == n and bad == 0
    worst = max(ratios) if ratios else float("inf")
    ok = complete and worst <= GATE
    print(f"pairs {len(ratios)}/{n}, failed or over 60 s: {bad}, median ratio "
          f"{statistics.median(ratios) if ratios else None}, max {worst}, gate {GATE}: {'PASS' if ok else 'FAIL'}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
