#!/usr/bin/env python3
"""bench/postgres/screen_outbox.sh: the outbox twin of screen_run.sh (whose
shared logic tests/test_screen_runner.py covers). A fake load records each
configuration's argv and environment and stands in for blk_sample.sh.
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
open(f"{d}/argv", "w").write(" ".join(sys.argv[1:]) + " env PG_SETTINGS=" + os.environ.get("PG_SETTINGS", "")
                             + " PG_OUTBOX=" + os.environ.get("PG_OUTBOX", ""))
fault = os.environ.get("FAULT", "")
while not os.path.exists(f"{d}/blk.go"):
    time.sleep(0.05)
open(f"{d}/blk.txt", "w").write(f"queued 9\\nflush_or_fua {0 if fault in ('noflush:' + i, 'early:' + i) else 4}\\n")
open(f"{d}/blk.done", "w").close()
if fault == "early:" + i:
    sys.exit(2)
acks, t0 = sys.argv[sys.argv.index("load") + 3], 1000000000000
with open(acks, "w") as f:
    for k in range(60):
        f.write(f"a 1 2 {t0 + k} {t0 + 10_000_000_000 + k * 500_000_000}\\n")
"""
fails = []


def run(fault="", ids="OB-01 OB-02 OB-12", extra=None):
    d = tempfile.mkdtemp(prefix="snc-obtest-")
    out, scratch, fake = f"{d}/out", f"{d}/scratch", f"{d}/fake_load.py"
    open(fake, "w").write(FAKE)
    env = {k: v for k, v in os.environ.items() if k not in ("PG_SETTINGS", "PG_OUTBOX")}
    env.update(SCREEN_TEST="1", SCREEN_SERVER_CPUS="0", SCREEN_CLIENT_CPUS="0", SCREEN_LOAD=fake, SCREEN_IDENTITY="true",
               SCREEN_BLK_DELAY="0", SCREEN_BLK_WAIT="3", SCREEN_IDS=ids, FAULT=fault,
               SCREEN_NOFILE=subprocess.run(["bash", "-c", "ulimit -n"], capture_output=True, text=True).stdout.strip())
    env.update(extra or {})
    rc = subprocess.run(["bash", "bench/postgres/screen_outbox.sh", out, scratch, "/pgbin"], cwd=ROOT, env=env,
                        capture_output=True).returncode
    status = open(f"{out}/status.txt").read() if os.path.exists(f"{out}/status.txt") else ""
    argv = {i: open(f"{scratch}/{i}/argv").read() for i in ids.split() if os.path.exists(f"{scratch}/{i}/argv")}
    subprocess.run(["rm", "-rf", d])
    return rc, status, argv


def case(name, ok):
    print(f"{'ok  ' if ok else 'FAIL'} {name}")
    if not ok:
        fails.append(name)


rc, st, argv = run()
case("all pass: COMPLETE, screen rate from the ack log",
     rc == 0 and st.endswith("COMPLETE\nrunner exit 0\n") and "OB-12 exit 0 screen 2 ops/s flush_or_fua 4" in st)
case("tuning.json shapes: PGBIN, 4 conns, PG_SETTINGS and PG_OUTBOX per configuration",
     all(a.startswith("load /pgbin build/resp_bench ") and "--conns 4 --depth 1024" in a
         and "--rate 1000000 --warmup 10 --seconds 30 --drain-s 10 --transfer 100" in a for a in argv.values())
     and 'PG_SETTINGS={"max_connections":"300","shared_buffers":"8GB"} PG_OUTBOX=2,100,1' in argv.get("OB-01", "")
     and '"commit_delay":"50","commit_siblings":"5"}' in argv.get("OB-02", "") and "PG_OUTBOX=8,1000,1" in argv.get("OB-12", ""))
rc, st, argv = run("early:OB-02")
case("a load that fails early: screen none, the screens go on",
     rc == 0 and "OB-02 exit 2 screen none" in st and "OB-12 exit 0" in st)
rc, st, argv = run("noflush:OB-02")
case("no flush after a clean load: INCOMPLETE, stops", rc == 1 and "INCOMPLETE: OB-02: blktrace" in st and "OB-12" not in argv)
rc, st, argv = run(extra={"PG_SETTINGS": "{}"})
case("PG_SETTINGS in the environment: refuses", rc == 1 and "INCOMPLETE: PG_SETTINGS" in st and not argv)
print("FAIL " + ", ".join(fails) if fails else "PASS")
sys.exit(1 if fails else 0)
