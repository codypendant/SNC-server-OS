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
open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "argv"), "w").write(" ".join(sys.argv[1:]))
fault = os.environ.get("FAULT", "")
print(f"verify: 10 accounts, 0 mismatches  scans 1  in_doubt 0  sum 1 expected 1: {'FAILED' if fault == 'verify:' + r else 'ok'}")
print(f"  drained {'no' if fault == 'drain:' + r else 'yes'}")
sys.exit(int(fault.split(':')[2]) if fault.startswith('exit:' + r + ':') else 0)
"""
fails = []


def run(fault="", identity="true", existing=False, scratch_used=False, defaults=False, extra=None):
    d = tempfile.mkdtemp(prefix="snc-tb1test-")
    out, scratch, fake = f"{d}/out", f"{d}/scratch", f"{d}/fake_load.py"
    open(fake, "w").write(FAKE)
    if existing:
        os.makedirs(out)
        open(f"{out}/status.txt", "w").write("earlier\n")
    if scratch_used:
        os.makedirs(scratch)
        open(f"{scratch}/old", "w").write("earlier\n")
    env = {k: v for k, v in os.environ.items() if not k.startswith("RESTATE_")}
    env.update(TB1_TEST="1", TB1_SERVER_CPUS="0", TB1_LOAD=fake, TB1_IDENTITY=identity, FAULT=fault,
               TB1_NOFILE=subprocess.run(["bash", "-c", "ulimit -n"], capture_output=True, text=True).stdout.strip())
    if not defaults:
        env.update(TB1_POINTS="2500:1 5000:1", TB1_CLIENT_CPUS="0", TB1_OBJECTS="10")
    env.update(extra or {})
    rc = subprocess.run(["bash", "bench/restate/tb1_run.sh", out, scratch], cwd=ROOT, env=env,
                        capture_output=True).returncode
    status = open(f"{out}/status.txt").read() if os.path.exists(f"{out}/status.txt") else ""
    files = set(os.listdir(out)) if os.path.isdir(out) else set()
    kept = os.path.exists(f"{scratch}/r2500/acks") or fault == "identity" or scratch_used
    argv = {r: open(f"{scratch}/r{r}/argv").read() for r in ("2500", "5000") if os.path.exists(f"{scratch}/r{r}/argv")}
    subprocess.run(["rm", "-rf", d])
    return rc, status, files, kept, argv


def case(name, ok):
    print(f"{'ok  ' if ok else 'FAIL'} {name}")
    if not ok:
        fails.append(name)


rc, st, files, kept, _ = run()
case("both points pass: COMPLETE, exit 0", rc == 0 and st.endswith("COMPLETE\nrunner exit 0\n") and "INCOMPLETE" not in st
     and {"load-2500.txt", "load-5000.txt", "server-2500.log", "server-5000.log"} <= files and kept)

rc, st, files, kept, _ = run("exit:2500:3")
case("first load exits 3: stops, exit 3, INCOMPLETE, logs kept",
     rc == 3 and "rate 2500 exit 3" in st and st.endswith("runner exit 3\n") and "INCOMPLETE" in st and "COMPLETE\n" not in st.replace("INCOMPLETE", "")
     and "load-5000.txt" not in files and {"load-2500.txt", "server-2500.log"} <= files and kept)

rc, st, files, kept, _ = run("verify:2500")
case("first conservation check fails: stops before the second point",
     rc == 1 and "INCOMPLETE: conservation check at rate 2500" in st and "load-5000.txt" not in files and kept)

rc, st, files, kept, _ = run("drain:5000")
case("second point does not drain: INCOMPLETE, first point's evidence kept",
     rc == 1 and "INCOMPLETE: rate 5000 did not drain" in st and "COMPLETE\n" not in st.replace("INCOMPLETE", "")
     and {"load-2500.txt", "load-5000.txt", "server-5000.log"} <= files and kept)

rc, st, files, kept, _ = run("exit:5000:7")
case("second load exits 7: exit 7, INCOMPLETE", rc == 7 and "rate 5000 exit 7" in st and "INCOMPLETE" in st)

rc, st, files, kept, _ = run("identity", identity="false")
case("identity mismatch: no load runs, INCOMPLETE", rc == 1 and "INCOMPLETE: identity" in st
     and not any(f.startswith("load-") for f in files))

rc, st, files, kept, _ = run(existing=True)
case("earlier status.txt: refuses, earlier evidence untouched", rc == 2 and st == "earlier\n")

rc, st, files, kept, _ = run(scratch_used=True)
case("earlier scratch: refuses, writes nothing", rc == 2 and st == "" and kept)

rc, st, files, kept, _ = run(extra={"RESTATE_BIFROST__DEFAULT_PROVIDER": "local"})
case("RESTATE_* in the environment: refuses to run", rc == 1 and "INCOMPLETE: RESTATE_" in st
     and not any(f.startswith("load-") for f in files))

rc, st, files, kept, argv = run(defaults=True)
want = {"2500": "--seconds 600", "5000": "--seconds 300"}
case("default points: 2500 for 600 s then 5000 for 300 s, RS-01 shape",
     rc == 0 and set(argv) == {"2500", "5000"} and all(
         f"--rate {r} " in a and want[r] in a and "--verify" in a and "--objects 1000000 " in a
         and "--cpus 18,20,22,24,26,28,30,32 " in a and "--conns 64 --depth 1024" in a for r, a in argv.items()))

print("FAIL " + ", ".join(fails) if fails else "PASS")
sys.exit(1 if fails else 0)
