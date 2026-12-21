#!/usr/bin/env python3
"""B1 runner rehearsal at small scale, on a disposable host (CI VM or cloud container, never the R640): one real
bisection step of bench/b1.py on SYSTEM at POINT, with the real identity check. Checks: the session ran one step,
every measure B1 judges was parsed, the conservation check passed, the run exited 0, and nothing it started is left
running. The verdict itself (pass or fail at 2,500 ops/s on a VM) is printed, not checked.
SNC code changed since the B1 freeze (bench/b2_snc.py --identity reports changed files on a clean checkout): the real
identity check must refuse the session (INCOMPLETE, no run), then the step is rehearsed on the current engine with the
identity check replaced by a stub (B1_TEST only).
  b1_rehearse.py SYSTEM POINT [PG-NN]   (from the repository root, built as in .github/workflows/durability.yml)
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, "bench")
import b2  # noqa: E402
import witness_state  # noqa: E402

system, point, config = sys.argv[1], sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else None
names = "snc_server|net_bench" if system == "snc" else "postgres|resp_bench"
before = set(subprocess.run(["pgrep", "-x", names], capture_output=True, text=True).stdout.split())
d = tempfile.mkdtemp(prefix=f"snc-b1-rehearse-{system}-")
open(f"{d}/sess.host.txt", "w").write("rehearsal\n")
env = {k: v for k, v in os.environ.items() if not k.startswith(("PG_", "RESTATE_"))}
env.update(B1_TEST="1", B1_OBJECTS="3000", B1_SERVER_CPUS="0,1", B1_CLIENT_CPUS="2,3", B1_MAX_RUNS="1")
auth = witness_state.Authority("build", d, witness_state.outside_server_ports()) if system == "snc" else None
if auth:
    env["SNC_SERVER_ARGS"] = " ".join(auth.args)
cmd = [sys.executable, "bench/b1.py", system, point, f"{d}/s", "--session", f"{d}/sess", *(["--config", config] if config else [])]
refused = []
if system == "snc":
    q = subprocess.run([sys.executable, "bench/b2_snc.py", "--identity", b2.FREEZE], capture_output=True, text=True)
    ident = json.loads(q.stdout) if q.stdout.startswith("{") else {}
    if q.returncode and ident.get("changed since freeze") and not ident.get("dirty"):
        print(f"SNC changed since freeze {b2.FREEZE}: {' '.join(ident['changed since freeze'][:10])}")
        p = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=1200)
        st = open(f"{d}/s/report/status.txt").read() if os.path.exists(f"{d}/s/report/status.txt") else ""
        refused = [w for w, b in (("real identity not refused", "INCOMPLETE: identity or effective configuration differs"
                                   not in st), ("refused session exit 0", p.returncode == 0),
                                  ("refused session ran", os.path.exists(f"{d}/s/runs.jsonl"))) if b]
        print("real identity check: " + ("; ".join(refused) if refused else "refused, as required"))
        shutil.rmtree(f"{d}/s", ignore_errors=True)
        open(f"{d}/identity", "w").write('#!/bin/sh\necho \'{"identity": "stub: rehearsal on post-freeze code"}\'\n')
        os.chmod(f"{d}/identity", 0o755)
        env["B1_IDENTITY"] = f"{d}/identity"
p = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=1200)
status = open(f"{d}/s/report/status.txt").read() if os.path.exists(f"{d}/s/report/status.txt") else ""
runs = [json.loads(x) for x in open(f"{d}/s/runs.jsonl")] if os.path.exists(f"{d}/s/runs.jsonl") else []
print(status + p.stderr)
for f in sorted(os.listdir(f"{d}/s/report")) if os.path.exists(f"{d}/s/report") else []:
    if f.startswith("run001") and f.endswith(".txt") or f.startswith("identity-") and "INCOMPLETE" in status:
        print(open(f"{d}/s/report/{f}").read()[-3000:])
need = ["errors", "rejected", "drained", "in_flight", "owed", "verify", "ops", "read_p99_ns", "deposit_p99_ns"]
need += ["probed", "misses", "skipped", "reads"] if point == "20" else []
r = runs[0] if len(runs) == 1 else {}
left = set(subprocess.run(["pgrep", "-x", names], capture_output=True, text=True).stdout.split()) - before
bad = refused + [w for w, b in (("not one run", len(runs) != 1), ("session exit", p.returncode != 0),
                      ("run exit", r.get("rc") != 0), ("missing " + ",".join(k for k in need if r.get(k) is None),
                                                         any(r.get(k) is None for k in need)),
                      ("conservation", r.get("verify") != "ok"), (f"left running {left}", bool(left))) if b]
if auth:
    auth.stop()
shutil.rmtree(d, ignore_errors=True)
print(f"verdict {r.get('verdict')} ({r.get('why')})")
print("FAIL " + "; ".join(bad) if bad else "PASS")
sys.exit(1 if bad else 0)
