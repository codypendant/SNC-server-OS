#!/usr/bin/env python3
"""bench/b1.py with a fake load and identity: B1's SLOs (read and deposit p99, probes at point 20 only), the A3
probe minimums, command shapes per system and point, resuming, and the fail-closed starts. Run from the repository
root."""
import json
import os
import subprocess
import sys
import tempfile

FAKE = r'''#!/usr/bin/env python3
import json, os, sys
system, d, args = sys.argv[1], sys.argv[2], sys.argv[3:]
rate, seconds = int(args[args.index("--rate") + 1]), int(args[args.index("--seconds") + 1])
cap, mode = int(os.environ["FAKE_CAP"]), os.environ.get("FAKE_MODE", "")
st = os.environ["FAKE_STATE"]
open(os.path.join(st, "argv"), "a").write(json.dumps([system, args, os.environ.get("PG_SETTINGS")]) + "\n")
seen = os.path.join(st, str(rate))
count = int(open(seen).read()) if os.path.exists(seen) else 0
open(seen, "w").write(str(count + 1))
open(os.path.join(d, "server.log"), "w").write("log\n")
ok = rate <= cap
p99 = 500000 if ok else 1500000
read = 2000000 if mode == "slowread" and not ok else 500000
print(f"  ops/s {rate}  errors 0\n  rejected 0 (0.0000% of ops)")
print(f"  read latency ns  n 9  p50 1  p95 2  p99 {read}  p99.9 4  max 5")
print(f"  deposit latency ns  n 9  p50 1  p95 2  p99 {p99 if mode != 'slowread' else 500000}  p99.9 4  max 5")
print(f"  scheduled_in_window {rate * seconds}  issued_by_end {rate * (seconds + 10)}  completed_in_window {rate * seconds}  achieved {rate} ops/s")
print(f"  in_flight_at_end 10  late_over_1ms 0  lateness p99 1000 ns\n  drained yes")
if "--probe-pct" in args:
    n = reads = int(0.002 * rate * seconds)
    skipped = 0
    if os.environ.get("FAKE_FIRST") and rate == 2500 and count == 0:
        n, skipped, reads = map(int, os.environ["FAKE_FIRST"].split())
    mark = os.path.join(st, "conf")
    if os.environ.get("FAKE_CONF") and seconds > 120 and not os.path.exists(mark):
        open(mark, "w").close()
        n, skipped, reads = map(int, os.environ["FAKE_CONF"].split())
    print(f"probe: pct 1.0000  slo_us 2000  grace_us 200  accounts 1024  probed {n}  misses {skipped}  miss_pct 0  skipped {skipped}  reads {reads}")
print("verify: 1001024 accounts, 0 mismatches  scans 2  in_doubt 0  sum 1 expected 1: ok")
'''
IDENT = '#!/bin/sh\necho \'{"fake": "identity"}\'\nexit ${FAKE_IDENT_RC:-0}\n'
fails, TMPS = [], []


def case(name, ok):
    print(f"{'ok  ' if ok else 'FAIL'} {name}")
    if not ok:
        fails.append(name)


def setup():
    tmp = tempfile.mkdtemp(prefix="snc-b1-test-")
    TMPS.append(tmp)
    os.makedirs(f"{tmp}/state")
    for name, body in (("fake.py", FAKE), ("ident.sh", IDENT)):
        open(f"{tmp}/{name}", "w").write(body)
        os.chmod(f"{tmp}/{name}", 0o755)
    open(f"{tmp}/sess.host.txt", "w").write("72 performance\nnuma_balancing 0\n")
    return tmp


def run(tmp, system="snc", point="20", env=None, extra=(), minutes="600"):
    e = {k: v for k, v in os.environ.items() if not k.startswith(("PG_", "RESTATE_"))}
    e.update(B1_TEST="1", B1_LOAD=f"{tmp}/fake.py", B1_IDENTITY=f"{tmp}/ident.sh", B1_SERVER_CPUS="0",
             FAKE_STATE=f"{tmp}/state", FAKE_CAP="10000")
    e.update(env or {})
    p = subprocess.run([sys.executable, "bench/b1.py", system, point, f"{tmp}/s", "--session", f"{tmp}/sess",
                        "--minutes", minutes, *extra], env=e, capture_output=True, text=True)
    status = open(f"{tmp}/s/report/status.txt").read() if os.path.exists(f"{tmp}/s/report/status.txt") else ""
    runs = [json.loads(x) for x in open(f"{tmp}/s/runs.jsonl")] if os.path.exists(f"{tmp}/s/runs.jsonl") else []
    argv = [json.loads(x) for x in open(f"{tmp}/state/argv")] if os.path.exists(f"{tmp}/state/argv") else []
    return p.returncode, status + p.stderr, runs, argv


t = setup()
rc, st, runs, argv = run(t)
case("snc point 20: bisection and three confirmations give the capacity",
     rc == 0 and "DONE capacity 10000 ops/s: three confirmation runs passed" in st
     and [x["kind"] for x in runs].count("confirm") == 3)
a = argv[0][1]
case("snc point 20 command: 20/50 mix, probes 1% at 2 ms + 200 us, verify, 8 x 1,024",
     "--transfer 20 --reads 50" in " ".join(a) and "--probe-pct 1.0 --probe-slo-us 2000 --probe-grace-us 200" in
     " ".join(a) and a[-2:] == ["--xfer-local", "-1"] and "--verify" in a and "--threads 8 --depth 1024" in " ".join(a) and argv[0][2] is None)

t = setup()
rc, st, runs, argv = run(t, point="0")
case("point 0: no probes, no probe line needed, capacity found",
     rc == 0 and "DONE capacity 10000 ops/s" in st and all("--probe-pct" not in x[1] for x in argv)
     and "--transfer 0 --reads 50" in " ".join(argv[0][1]))

t = setup()
rc, st, runs, argv = run(t, point="0", env={"FAKE_MODE": "slowread"})
case("read p99 over 1 ms fails the step", "fail (read p99 2000000 ns > 1 ms)" in st and "DONE capacity 10000" in st)

for name, first, want in (
        ("526 probes at a bisection step: invalid (A3 minimum 527), reruns once", "526 0 600",
         "invalid (526 probes < 527)"),
        ("527 probes at a bisection step: valid (A3)", "527 0 600", "pass"),
        ("582 probes, the real clients' draw at 2,500 ops/s: valid (A3)", "582 0 582", "pass"),
        ("7 of 600 probes skipped (> 1%): invalid, not a miss failure", "600 7 593",
         "invalid (skipped 7 > 1% of 600 probes)"),
        ("6 of 600 probes skipped (1%): valid", "600 6 594", "pass"),
        ("569 probe reads for 600 expected (> 5% under): invalid", "600 0 569",
         "invalid (probe reads 569 more than 5% from 600)"),
        ("631 probe reads for 600 expected (> 5% over): invalid", "631 0 631",
         "invalid (probe reads 631 more than 5% from 600)"),
        ("570 probe reads (5% under): valid", "600 0 570", "pass")):
    t = setup()
    rc, st, runs, argv = run(t, env={"FAKE_FIRST": first})
    case(name, f"bisect 2500 ops/s 120 s: {want}" in st and runs[0]["verdict"] == want.split()[0]
         and (want == "pass" or runs[1]["rate"] == 2500 and runs[1]["verdict"] == "pass") and rc == 0)
for n, want in ((2835, "invalid"), (2836, "pass")):
    t = setup()
    rc, st, runs, argv = run(t, env={"FAKE_CONF": f"{n} 0 3000"})
    conf = [x for x in runs if x["kind"] == "confirm"]
    case(f"{n} probes at a 150 s confirmation run (3,000 expected): {want} (A3 minimum 2,836)",
         conf[0]["seconds"] == 150 and conf[0]["verdict"] == want and "DONE capacity 10000" in st)
t = setup()
rc, st, runs, argv = run(t, env={"FAKE_FIRST": "630 0 630"})
case("630 probe reads (5% over): valid", runs[0]["rate"] == 2500 and runs[0]["verdict"] == "pass")

t = setup()
rc, st, runs, argv = run(t, system="postgres", extra=("--config", "PG-07"))
case("postgres: --conns and PG_SETTINGS from tuning.json, no --xfer-local",
     rc == 0 and argv[0][1][:2] == ["--conns", "4"] and json.loads(argv[0][2])["commit_delay"] == "50"
     and "--xfer-local" not in argv[0][1] and runs[0]["config"] == "PG-07")

for name, system, extra, want in (
        ("postgres without --config refused", "postgres", (), "required for postgres"),
        ("snc with --config refused", "snc", ("--config", "PG-01"), "refused for snc"),
        ("unknown configuration refused", "postgres", ("--config", "OB-02"), "not a postgres-b1 entry")):
    t = setup()
    rc, st, runs, argv = run(t, system=system, extra=extra)
    case(name, rc != 0 and want in st and not argv)

t = setup()
rc, st, runs, argv = run(t, env={"FAKE_IDENT_RC": "1"})
case("identity differs: INCOMPLETE, no run", rc == 1 and "INCOMPLETE: identity" in st and not argv)

t = setup()
rc, st, runs, argv = run(t, env={"PG_SETTINGS": "{}"})
case("PG_SETTINGS in the environment: INCOMPLETE", rc == 1 and "INCOMPLETE: PG_* or RESTATE_*" in st and not argv)

t = setup()
os.remove(f"{t}/sess.host.txt")
rc, st, runs, argv = run(t)
case("no host.txt: INCOMPLETE", rc == 1 and "INCOMPLETE: no" in st and not argv)

t = setup()
rc, st, runs, argv = run(t, env={"B1_MAX_RUNS": "3"})
rc2, st2, runs2, _ = run(t)
case("pause after 3 runs, then resume to the same capacity",
     "PAUSED before" in st and len(runs) == 3 and "DONE capacity 10000" in st2 and runs2[:3] == runs)

t = setup()
run(t, env={"B1_MAX_RUNS": "1"})
rc, st, runs, argv = run(t, point="0")
case("runs of another point in runs.jsonl: INCOMPLETE", rc == 1 and "another system, point" in st)

peer = setup()
run(peer, system="postgres", extra=("--config", "PG-07"), env={"FAKE_CAP": "5000"})
t = setup()
rc, st, runs, argv = run(t, extra=("--peer", f"{peer}/s"))
conf = [x for x in runs if x["kind"] == "confirm"]
case("--peer: confirmations run the peer's longer window (300 s, not this rate's 150 s); bisection stays 120 s",
     rc == 0 and "DONE capacity 10000" in st and len(conf) == 3 and all(x["seconds"] == 300 for x in conf)
     and all(x["seconds"] == 120 for x in runs if x["kind"] == "bisect") and "at least 300 s" in st)

src = setup()
run(src)
t = setup()
os.makedirs(f"{t}/s")
open(f"{t}/s/runs.jsonl", "w").writelines(x for x in open(f"{src}/s/runs.jsonl") if '"kind": "bisect"' in x)
before = open(f"{peer}/s/runs.jsonl").read()
rc, st, runs, argv = run(t, extra=("--peer", f"{peer}/s"))
new = runs[len([x for x in runs if x["kind"] == "bisect"]):]
case("bisection copied, peer given: only the confirmation phase reruns, at 300 s; the peer's file is unchanged",
     rc == 0 and len(argv) == 3 and [x["kind"] for x in new] == ["confirm"] * 3
     and all(x["seconds"] == 300 for x in new) and open(f"{peer}/s/runs.jsonl").read() == before)

fast = setup()
run(fast, system="postgres", extra=("--config", "PG-07"), env={"FAKE_CAP": "40000"})
t = setup()
rc, st, runs, argv = run(t, env={"FAKE_CAP": "5000"}, extra=("--peer", f"{fast}/s"))
conf = [x for x in runs if x["kind"] == "confirm"]
case("--peer needing a shorter window: confirmations keep their own longer one (300 s, not 120 s)",
     rc == 0 and "DONE capacity 5000" in st and len(conf) == 3 and all(x["seconds"] == 300 for x in conf))

t = setup()
run(t)
rc, st, runs, argv = run(t, extra=("--peer", f"{peer}/s"))
case("--peer on a search whose confirmations ran shorter: INCOMPLETE, no new run",
     rc == 1 and "confirmation runs shorter than 300 s" in st and len(runs) == len(argv))

mixed = setup()
os.makedirs(f"{mixed}/s")
recs = [json.loads(x) for x in open(f"{peer}/s/runs.jsonl")]
recs[0]["config"] = "PG-08"
open(f"{mixed}/s/runs.jsonl", "w").writelines(json.dumps(x) + "\n" for x in recs)
not_b1 = setup()
os.makedirs(f"{not_b1}/s")
open(f"{not_b1}/s/runs.jsonl", "w").writelines(json.dumps(dict(json.loads(x), system="restate")) + "\n"
                                               for x in open(f"{peer}/s/runs.jsonl"))

for name, other in (("--peer with two configurations", f"{mixed}/s"), ("--peer of a non-B1 system", f"{not_b1}/s"),
                    ("--peer of the same system", f"{src}/s"), ("--peer of another point", None),
                    ("--peer not finished", None), ("--peer missing", "/nonexistent")):
    if name == "--peer of another point":
        o = setup()
        run(o, system="postgres", point="0", extra=("--config", "PG-07"))
        other = f"{o}/s"
    elif name == "--peer not finished":
        o = setup()
        run(o, system="postgres", extra=("--config", "PG-07"), env={"B1_MAX_RUNS": "2"})
        other = f"{o}/s"
    t = setup()
    rc, st, runs, argv = run(t, extra=("--peer", other))
    case(f"{name}: INCOMPLETE, no run", rc == 1 and "is not a finished search of the other system" in st and not argv)

for tmp in TMPS:
    subprocess.run(["rm", "-rf", tmp])
print("FAIL " + ", ".join(fails) if fails else "PASS")
sys.exit(1 if fails else 0)
