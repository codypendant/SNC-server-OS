#!/usr/bin/env python3
"""bench/postgres/screen_b1.sh: the B1 twin of screen_outbox.sh. A fake load
records each configuration's argv and environment and stands in for
blk_sample.sh.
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


def run(fault="", ids="PG-01 PG-04 PG-12", extra=None):
    d = tempfile.mkdtemp(prefix="snc-pgtest-")
    out, scratch, fake = f"{d}/out", f"{d}/scratch", f"{d}/fake_load.py"
    open(fake, "w").write(FAKE)
    env = {k: v for k, v in os.environ.items() if k not in ("PG_SETTINGS", "PG_OUTBOX")}
    env.update(SCREEN_TEST="1", SCREEN_SERVER_CPUS="0", SCREEN_CLIENT_CPUS="0", SCREEN_LOAD=fake, SCREEN_IDENTITY="true",
               SCREEN_BLK_DELAY="0", SCREEN_BLK_WAIT="3", SCREEN_IDS=ids, FAULT=fault,
               SCREEN_NOFILE=subprocess.run(["bash", "-c", "ulimit -n"], capture_output=True, text=True).stdout.strip())
    env.update(extra or {})
    rc = subprocess.run(["bash", "bench/postgres/screen_b1.sh", out, scratch, "/pgbin"], cwd=ROOT, env=env,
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
     rc == 0 and st.endswith("COMPLETE\nrunner exit 0\n") and "PG-12 exit 0 screen 2 ops/s flush_or_fua 4" in st)
case("tuning.json shapes: PGBIN, conns, the 20% transfer point, PG_SETTINGS and no PG_OUTBOX",
     all(a.startswith("load /pgbin build/resp_bench ") and " --depth 1024" in a
         and "--rate 1000000 --warmup 10 --seconds 30 --drain-s 10 --transfer 20 --reads 50 " in a
         and a.endswith(" PG_OUTBOX=") for a in argv.values())
     and "--conns 2 " in argv.get("PG-01", "") and "--conns 8 " in argv.get("PG-12", "")
     and 'PG_SETTINGS={"max_connections":"300","shared_buffers":"8GB"} ' in argv.get("PG-01", "")
     and '"commit_delay":"50","commit_siblings":"5","wal_buffers":"64MB"}' in argv.get("PG-04", ""))
rc, st, argv = run("early:PG-04")
case("a load that fails early: screen none, the screens go on",
     rc == 0 and "PG-04 exit 2 screen none" in st and "PG-12 exit 0" in st)
rc, st, argv = run("noflush:PG-04")
case("no flush after a clean load: INCOMPLETE, stops", rc == 1 and "INCOMPLETE: PG-04: blktrace" in st and "PG-12" not in argv)
for var in ("PG_SETTINGS", "PG_OUTBOX"):
    rc, st, argv = run(extra={var: "{}"})
    case(f"{var} in the environment: refuses", rc == 1 and "INCOMPLETE: PG_SETTINGS or PG_OUTBOX" in st and not argv)
rc, st, argv = run(ids="PG-99")
case("an ID not in tuning.json: INCOMPLETE", rc == 1 and "INCOMPLETE: PG-99 not in tuning.json" in st)
print("FAIL " + ", ".join(fails) if fails else "PASS")
sys.exit(1 if fails else 0)
