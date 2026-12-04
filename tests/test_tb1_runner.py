#!/usr/bin/env python3
"""bench/restate/tb1_run.sh fails closed (Codex review of #216): a fake load
fails in each way at each point, and the runner must stop there, keep the exit
status and logs, say INCOMPLETE, never say COMPLETE, and keep the scratch data.
"""
import os
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FAKE = """import os, sys
r = sys.argv[sys.argv.index("--rate") + 1]
open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "server.log"), "w").write(f"server {r}\\n")
open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "acks"), "w").write("a\\n")
fault = os.environ.get("FAULT", "")
print(f"verify: 10 accounts, 0 mismatches  scans 1  in_doubt 0  sum 1 expected 1: {'FAILED' if fault == 'verify:' + r else 'ok'}")
print(f"  drained {'no' if fault == 'drain:' + r else 'yes'}")
sys.exit(int(fault.split(':')[2]) if fault.startswith('exit:' + r + ':') else 0)
"""
fails = []


def run(fault="", identity="true", existing=False):
    d = tempfile.mkdtemp(prefix="snc-tb1test-")
    out, scratch, fake = f"{d}/out", f"{d}/scratch", f"{d}/fake_load.py"
    open(fake, "w").write(FAKE)
    if existing:
        os.makedirs(out)
        open(f"{out}/status.txt", "w").write("earlier\n")
    env = dict(os.environ, TB1_POINTS="2500:1 5000:1", TB1_SERVER_CPUS="0", TB1_CLIENT_CPUS="0", TB1_OBJECTS="10",
               TB1_NOFILE=subprocess.run(["bash", "-c", "ulimit -n"], capture_output=True, text=True).stdout.strip(),
               TB1_LOAD=fake, TB1_IDENTITY=identity, FAULT=fault)
    rc = subprocess.run(["bash", "bench/restate/tb1_run.sh", out, scratch], cwd=ROOT, env=env,
                        capture_output=True).returncode
    status = open(f"{out}/status.txt").read() if os.path.exists(f"{out}/status.txt") else ""
    files = set(os.listdir(out)) if os.path.isdir(out) else set()
    kept = os.path.exists(f"{scratch}/r2500/acks") or fault == "identity"
    subprocess.run(["rm", "-rf", d])
    return rc, status, files, kept


def case(name, ok):
    print(f"{'ok  ' if ok else 'FAIL'} {name}")
    if not ok:
        fails.append(name)


rc, st, files, kept = run()
case("both points pass: COMPLETE, exit 0", rc == 0 and st.endswith("COMPLETE\n") and "INCOMPLETE" not in st
     and {"load-2500.txt", "load-5000.txt", "server-2500.log", "server-5000.log"} <= files and kept)

rc, st, files, kept = run("exit:2500:3")
case("first load exits 3: stops, exit 3, INCOMPLETE, logs kept",
     rc == 3 and "rate 2500 exit 3" in st and "INCOMPLETE" in st and "COMPLETE\n" not in st.replace("INCOMPLETE", "")
     and "load-5000.txt" not in files and {"load-2500.txt", "server-2500.log"} <= files and kept)

rc, st, files, kept = run("verify:2500")
case("first conservation check fails: stops before the second point",
     rc == 1 and "INCOMPLETE: conservation check at rate 2500" in st and "load-5000.txt" not in files and kept)

rc, st, files, kept = run("drain:5000")
case("second point does not drain: INCOMPLETE, first point's evidence kept",
     rc == 1 and "INCOMPLETE: rate 5000 did not drain" in st and "COMPLETE\n" not in st.replace("INCOMPLETE", "")
     and {"load-2500.txt", "load-5000.txt", "server-5000.log"} <= files and kept)

rc, st, files, kept = run("exit:5000:7")
case("second load exits 7: exit 7, INCOMPLETE", rc == 7 and "rate 5000 exit 7" in st and "INCOMPLETE" in st)

rc, st, files, kept = run("identity", identity="false")
case("identity mismatch: no load runs, INCOMPLETE", rc == 1 and "INCOMPLETE: identity" in st
     and not any(f.startswith("load-") for f in files))

rc, st, files, kept = run(existing=True)
case("earlier status.txt: refuses, earlier evidence untouched", rc == 2 and st == "earlier\n")

print("FAIL " + ", ".join(fails) if fails else "PASS")
sys.exit(1 if fails else 0)
