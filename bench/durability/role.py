#!/usr/bin/env python3
"""T11 (docs/AFR_ROLE_LOSS_R_RL2_IMPL.md): R-RL-2's role transition across power
loss, under dlw.py. Pass: every mark of the engine run is clean, and the
negative control (role "standby" written before the record is removed) fails
at least one mark. A third run unlinks without the directory fsync; it is
reported, not judged (ext4 may order the unlink before the rename anyway).
Needs root, as dlw.py does.

  role.py BUILD [--marks N] [--seconds S] [--build-replay-log]
"""
import argparse
import json
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))


def dlw(build, marks, seconds, mode, extra):
    tool = os.path.join(build, "role_power_loss")
    load = [tool, "load", "d", str(2 * seconds + 10)] + ([mode] if mode else [])
    r = subprocess.run([sys.executable, os.path.join(here, "dlw.py"), "run", "--size-mb", "256", "--marks",
                        str(marks), "--interval", str(seconds / (marks + 2)), "--delay", "0.5", "--tight-ms", "0",
                        "--check", f"{tool} check d"] + extra + ["--"] + load,
                       capture_output=True, text=True)
    sys.stderr.write(r.stderr[-4000:])
    out = [line for line in r.stdout.splitlines() if line.startswith("{")]
    return json.loads(out[-1]) if out else {"result": "NO RESULT", "stdout": r.stdout[-2000:]}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("build")
    ap.add_argument("--marks", type=int, default=40)
    ap.add_argument("--seconds", type=float, default=12)
    ap.add_argument("--build-replay-log", action="store_true")
    a = ap.parse_args()
    extra = ["--build-replay-log"] if a.build_replay_log else []
    run = dlw(a.build, a.marks, a.seconds, "", extra)
    control = dlw(a.build, a.marks, a.seconds, "reversed", extra)
    nofsync = dlw(a.build, a.marks, a.seconds, "nofsync", extra)
    ok = run.get("result") == "ok" and bool(control.get("failed")) and control.get("rc") == 0
    print(json.dumps({"run": run, "control": control, "nofsync (reported)": nofsync, "result": "ok" if ok else "FAILED"}))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
