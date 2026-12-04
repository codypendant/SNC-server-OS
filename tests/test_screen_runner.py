#!/usr/bin/env python3
"""bench/restate/screen_run.sh: a fake load records each configuration's
argv and stands in for blk_sample.sh. A failed load is recorded and the screens
go on; an identity mismatch or a missing or flush-free blktrace sample stops
the run INCOMPLETE; nothing is in OUT until the end, and scratch is kept.
"""
import os
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FAKE = """import os, sys, time
d = os.path.dirname(os.environ["DLW_MNT"])
i = os.path.basename(d)
open(f"{d}/server.log", "w").write("server\\n")
open(f"{d}/argv", "w").write(" ".join(sys.argv[1:]) + " env " + " ".join(sorted(k + "=" + v for k, v in os.environ.items() if k.startswith("RESTATE_"))))
fault = os.environ.get("FAULT", "")
while not os.path.exists(f"{d}/blk.go"):
    time.sleep(0.05)
if fault != "noblk:" + i:
    open(f"{d}/blk.txt", "w").write(f"queued 9\\nflush_or_fua {0 if fault in ('noflush:' + i, 'early:' + i) else 4}\\n")
    open(f"{d}/blk.done", "w").close()
if fault == "early:" + i:
    sys.exit(2)
acks = sys.argv[sys.argv.index("load") + 3]
t0 = 1000000000000
with open(acks, "w") as f:
    f.write("c 1 0 0 5\\n")
    for k in range(50):
        f.write(f"a 1 2 {t0 + k} {t0 + 10_000_000_000 + k * 600_000_000}\\n")
    f.write(f"d 1 2 {t0} 0\\n")
sys.exit(3 if fault == "exit:" + i else 0)
"""
fails = []


def run(fault="", identity="true", existing=False, scratch_used=False, ids="RS-01 RS-09 RS-12", extra=None):
    d = tempfile.mkdtemp(prefix="snc-screentest-")
    out, scratch, fake = f"{d}/out", f"{d}/scratch", f"{d}/fake_load.py"
    open(fake, "w").write(FAKE)
    if existing:
        os.makedirs(out)
        open(f"{out}/status.txt", "w").write("earlier\n")
    if scratch_used:
        os.makedirs(scratch)
        open(f"{scratch}/old", "w").write("earlier\n")
    env = {k: v for k, v in os.environ.items() if not k.startswith("RESTATE_")}
    env.update(SCREEN_TEST="1", SCREEN_SERVER_CPUS="0", SCREEN_CLIENT_CPUS="0", SCREEN_LOAD=fake,
               SCREEN_IDENTITY=identity, SCREEN_BLK_DELAY="0", SCREEN_BLK_WAIT="3", SCREEN_IDS=ids, FAULT=fault,
               SCREEN_NOFILE=subprocess.run(["bash", "-c", "ulimit -n"], capture_output=True, text=True).stdout.strip())
    env.update(extra or {})
    rc = subprocess.run(["bash", "bench/restate/screen_run.sh", out, scratch], cwd=ROOT, env=env,
                        capture_output=True).returncode
    status = open(f"{out}/status.txt").read() if os.path.exists(f"{out}/status.txt") else ""
    files = set(os.listdir(out)) if os.path.isdir(out) else set()
    argv = {i: open(f"{scratch}/{i}/argv").read() for i in ids.split() if os.path.exists(f"{scratch}/{i}/argv")}
    stop = os.path.exists(f"{scratch}/stop")
    subprocess.run(["rm", "-rf", d])
    return rc, status, files, argv, stop


def case(name, ok):
    print(f"{'ok  ' if ok else 'FAIL'} {name}")
    if not ok:
        fails.append(name)


rc, st, files, argv, stop = run()
case("all pass: a line each, COMPLETE, exit 0, evidence in OUT, stop written",
     rc == 0 and st.endswith("COMPLETE\nrunner exit 0\n") and "INCOMPLETE" not in st and stop
     and all(f"{i} exit 0 screen 2 ops/s flush_or_fua 4" in st for i in ("RS-01", "RS-09", "RS-12"))
     and {"env.txt", "rate-RS-09.txt", "load-RS-09.txt", "server-RS-09.log", "blk-RS-09.txt", "identity-RS-09.json"} <= files)
case("tuning.json shapes: conns and RESTATE_* per configuration, closed-loop 30 s",
     "--conns 64 --depth 1024" in argv.get("RS-01", "") and "--conns 1024 --depth 1024" in argv.get("RS-12", "")
     and "RESTATE_DEFAULT_NUM_PARTITIONS=24" in argv.get("RS-01", "")
     and all("--rate 1000000 --warmup 10 --seconds 30 --drain-s 10 --transfer 100" in a and "--verify" not in a
             and "--objects 1000000 " in a for a in argv.values()))

rc, st, files, argv, _ = run("exit:RS-09")
case("a load exits 3: recorded, the screens go on, COMPLETE",
     rc == 0 and "RS-09 exit 3" in st and "RS-12 exit 0" in st and st.endswith("COMPLETE\nrunner exit 0\n"))

rc, st, files, argv, _ = run("early:RS-09")
case("a load that fails before any transfer: screen none, no flush required, the screens go on",
     rc == 0 and "RS-09 exit 2 screen none flush_or_fua 0" in st and "RS-12 exit 0 screen 2 ops/s" in st
     and st.endswith("COMPLETE\nrunner exit 0\n") and "rate-RS-09.txt" not in files)

rc, st, files, argv, stop = run("noflush:RS-09")
case("a sample with no flush or FUA: stops INCOMPLETE, later configurations not run",
     rc == 1 and "INCOMPLETE: RS-09: blktrace sample shows no flush" in st and "RS-12" not in argv and stop
     and "RS-01 exit 0" in st and "load-RS-09.txt" in files)

rc, st, files, argv, _ = run("noblk:RS-01")
case("no sample: stops INCOMPLETE", rc == 1 and "INCOMPLETE: RS-01: no blktrace sample" in st and "RS-09" not in argv)

rc, st, files, argv, _ = run(identity="false")
case("identity mismatch: no load runs, INCOMPLETE", rc == 1 and "INCOMPLETE: RS-01: identity" in st and not argv)

rc, st, files, argv, _ = run(existing=True)
case("earlier status.txt: refuses, untouched", rc == 2 and st == "earlier\n")

rc, st, files, argv, _ = run(scratch_used=True)
case("earlier scratch: refuses, writes nothing", rc == 2 and st == "" and not files)

rc, st, files, argv, _ = run(extra={"RESTATE_BIFROST__DEFAULT_PROVIDER": "local"})
case("RESTATE_* in the environment: refuses", rc == 1 and "INCOMPLETE: RESTATE_" in st and not argv)

rc, st, files, argv, _ = run(ids="RS-99")
case("unknown configuration: INCOMPLETE", rc == 1 and "INCOMPLETE: RS-99 not in tuning.json" in st)

d = tempfile.mkdtemp(prefix="snc-blktest-")
os.makedirs(f"{d}/bin"); os.makedirs(f"{d}/s/RS-01"); os.makedirs(f"{d}/s/RS-02")
open(f"{d}/bin/blktrace", "w").write("#!/bin/sh\necho \"$@\" > " + d + "/blktrace.argv\n")
open(f"{d}/bin/blkparse", "w").write("#!/bin/sh\nprintf 'Q FWS rs:wal\\nQ W rs:wal\\nC FWS rs:wal\\nQ WFS jbd2/sdc1-8\\nQ FN rs:wal\\nQ R x\\n'\n")
os.chmod(f"{d}/bin/blktrace", 0o755); os.chmod(f"{d}/bin/blkparse", 0o755)
open(f"{d}/s/RS-01/blk.go", "w").close()
p = subprocess.Popen(["bash", "bench/blk_sample.sh", f"{d}/s", "/dev/sdz", "RS-01", "RS-02"], cwd=ROOT,
                     env=dict(os.environ, PATH=f"{d}/bin:" + os.environ["PATH"]))
for _ in range(100):
    if os.path.exists(f"{d}/s/RS-01/blk.done"):
        break
    subprocess.run(["sleep", "0.05"])
blk = open(f"{d}/s/RS-01/blk.txt").read() if os.path.exists(f"{d}/s/RS-01/blk.txt") else ""
open(f"{d}/s/stop", "w").close()
try:
    prc = p.wait(5)
except subprocess.TimeoutExpired:
    p.kill(); prc = None
case("sampler: counts queued requests with F in RWBS, traces DEV 10 s, ends on stop",
     "queued 5\nflush_or_fua 3\n" in blk and "by rs:wal 2\n" in blk and "by jbd2/sdc1-8 1\n" in blk and "device /dev/sdz" in blk and prc == 0
     and "-d /dev/sdz -w 10" in open(f"{d}/blktrace.argv").read() and not os.path.exists(f"{d}/s/RS-02/blk.txt"))
subprocess.run(["rm", "-rf", d])

print("FAIL " + ", ".join(fails) if fails else "PASS")
sys.exit(1 if fails else 0)
