#!/usr/bin/env python3
"""bench/b2.py with a fake load and identity: bisection, confirmation, invalid reruns, C3, the low-rate floor,
pausing and resuming, and the fail-closed starts. Run from the repository root."""
import json
import math
import os
import subprocess
import sys
import tempfile
import time

FREEZE = "833ef22"

FAKE = r'''#!/usr/bin/env python3
import os, sys
system, d, args = sys.argv[1], sys.argv[2], sys.argv[3:]
rate, seconds = int(args[args.index("--rate") + 1]), int(args[args.index("--seconds") + 1])
cap, mode = int(os.environ["FAKE_CAP"]), os.environ.get("FAKE_MODE", "")
n = int(0.002 * rate * seconds)
seen = os.path.join(os.environ["FAKE_STATE"], f"{rate}")
count = int(open(seen).read()) if os.path.exists(seen) else 0
open(seen, "w").write(str(count + 1))
open(os.path.join(d, "server.log"), "w").write("log\n")
if mode == "hang":
    import subprocess
    srv = subprocess.Popen(["sleep", "600"], start_new_session=True)
    open(os.path.join(os.environ["FAKE_STATE"], "srv"), "w").write(str(srv.pid))
    open(os.path.join(os.environ["FAKE_STATE"], "pid"), "w").write(str(os.getpid()))
    import time; time.sleep(600)
if mode == "garbage" and rate == 2500 and count < int(os.environ.get("FAKE_BAD", 1)):
    print("nothing useful"); sys.exit(1)
bad = seconds > 120 and rate == int(os.environ.get("FAKE_BADRATE", 0))
if mode in ("confgarbage", "confmix") and bad and count in (1, 2):
    print("nothing useful"); sys.exit(1)
ok = rate <= cap and not (bad and (mode == "confirmfail" or mode == "confmix" and count == 4))
miss = 0 if ok else n // 10
late = 5000000 if mode == "c3" and not ok else 1000
print(f"  ops/s {rate}  errors 0\n  rejected 0 (0.0000% of ops)")
print(f"  transfer latency ns  n 9  p50 1  p95 2  p99 3  p99.9 4  max 5")
print(f"  scheduled_in_window {rate * seconds}  issued_by_end {rate * (seconds + 10)}  completed_in_window {rate * seconds}  achieved {rate} ops/s")
print(f"  in_flight_at_end 10  late_over_1ms 0  lateness p99 {late} ns\n  drained {'yes' if ok else 'no'}")
if mode == "fewprobes" and rate == 2500 and count == 0:
    n = int(os.environ["FAKE_PROBES"])
flag = os.path.join(os.environ["FAKE_STATE"], "confprobes")
if mode == "confprobes" and seconds > 120 and not os.path.exists(flag):
    open(flag, "w").close()
    n = int(os.environ["FAKE_PROBES"])
print(f"probe: pct 0.2000  slo_us 10000  grace_us 1000  accounts 1024  probed {n}  misses {miss}  miss_pct 0  skipped 0  reads {n}")
print(f"verify: 1001024 accounts, 0 mismatches  scans 2  in_doubt 0  sum 1 expected 1: {'ok' if ok else 'FAILED'}")
sys.exit(3 if mode == "exitpass" and rate == 2500 and count == 0 else 0 if ok else 1)
'''
RECOVER = '#!/bin/sh\necho \'{"recovery": "settled", "rate": \'$3\', "serve_s": 1.5, "settle_s": 2.5}\'\necho \'{"mark_ns": 1, "bad": 0}\'\n'
IDENT = '#!/bin/sh\necho \'{"fake": "identity"}\'\nexit ${FAKE_IDENT_RC:-0}\n'


def run(tmp, env, minutes="60", host=True):
    session = f"{tmp}/sess"
    if host and not os.path.exists(f"{session}.host.txt"):
        open(f"{session}.host.txt", "w").write("72 performance\nnuma_balancing 0\n")
    e = dict(os.environ, B2_TEST="1", B2_LOAD=f"{tmp}/fake.py", B2_IDENTITY=f"{tmp}/ident.sh", B2_SERVER_CPUS="0",
             B2_RECOVER=f"{tmp}/recover.sh",
             FAKE_STATE=f"{tmp}/state", **env)
    p = subprocess.run([sys.executable, "bench/b2.py", "restate", f"{tmp}/s", "--session", session,
                        "--minutes", minutes], env=e, capture_output=True, text=True)
    status = open(f"{tmp}/s/report/status.txt").read() if os.path.exists(f"{tmp}/s/report/status.txt") else ""
    runs = [json.loads(x) for x in open(f"{tmp}/s/runs.jsonl")] if os.path.exists(f"{tmp}/s/runs.jsonl") else []
    return p.returncode, status, runs


TMPS = []


def setup():
    tmp = tempfile.mkdtemp(prefix="snc-b2-test-")
    TMPS.append(tmp)
    os.makedirs(f"{tmp}/state")
    for name, body in (("fake.py", FAKE), ("ident.sh", IDENT), ("recover.sh", RECOVER)):
        open(f"{tmp}/{name}", "w").write(body)
        os.chmod(f"{tmp}/{name}", 0o755)
    return tmp


def check(name, cond, detail=""):
    print(("ok   " if cond else "FAIL ") + name + (f": {detail}" if not cond else ""))
    return cond


def main():
    good = True
    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000"})
    conf = [r for r in runs if r["kind"] == "confirm"]
    bis = [r["rate"] for r in runs if r["kind"] == "bisect"]
    good &= check("capacity: bisection from 2,500, doubling, to 5%", bis[:3] == [2500, 5000, 10000]
                  and "DONE capacity" in status and rc == 0, f"{bis} {status}")
    lo = max(r["rate"] for r in runs if r["kind"] == "bisect" and r["verdict"] == "pass")
    down = math.floor(lo / 1.05)
    hi = min(r["rate"] for r in runs if r["kind"] == "bisect" and r["verdict"] != "pass")
    good &= check("capacity: hi/lo <= 1.05 and lo <= true capacity", hi / lo <= 1.05 and lo <= 7000 < hi, f"{lo} {hi}")
    good &= check("capacity: three confirmations at lo with T from the window rule",
                  [r["rate"] for r in conf] == [lo] * 3 and all(r["seconds"] == min(600, max(120, math.ceil(3000 / (0.002 * lo))))
                                                               for r in conf)
                  and f"DONE capacity {lo} ops/s" in status, f"{conf} {status}")
    rec = [r for r in runs if r["kind"] == "recover"]
    good &= check("recovery: one run at 80% of the capacity, after the confirmations",
                  runs[-1]["kind"] == "recover" and len(rec) == 1 and rec[0]["rate"] == math.floor(0.8 * lo)
                  and rec[0]["verdict"] == "pass" and rec[0]["serve_s"] == 1.5, rec)

    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "2000"})
    good &= check("floor: a failed step at 2,500 ends 'below 2,500'; no recovery run (not comparable)",
                  [(r["kind"], r["rate"]) for r in runs] == [("bisect", 2500)]
                  and "DONE capacity below 2,500" in status and "recovery not run" in status, status)

    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "garbage", "FAKE_BAD": "1"})
    good &= check("invalid once: rerun at the same rate, then go on",
                  [r["verdict"] for r in runs[:2]] == ["invalid", "pass"] and runs[1]["rate"] == 2500, runs[:2])
    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "garbage", "FAKE_BAD": "2"})
    good &= check("invalid twice at 2,500: UNRESOLVED, not 'below 2,500', no recovery run",
                  len(runs) == 2 and "DONE capacity UNRESOLVED" in status and "recovery not run" in status, status)

    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "exitpass"})
    good &= check("a nonzero exit with passing measures is a harness failure: invalid, rerun",
                  runs[0]["verdict"] == "invalid" and "harness: exit 3" in runs[0]["why"]
                  and runs[1]["rate"] == 2500 and runs[1]["verdict"] == "pass", runs[:2])
    good &= check("a nonzero exit with failing measures is a workload failure: fail",
                  all(r["verdict"] == "fail" and r["rc"] == 1 for r in runs if r["kind"] == "bisect" and r["rate"] > 7000),
                  [r for r in runs if r["rate"] > 7000])

    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "confgarbage", "FAKE_BADRATE": str(lo)})
    conf = [r["verdict"] for r in runs if r["kind"] == "confirm"]
    good &= check("a confirmation invalid twice with the others passing: UNRESOLVED, no recovery",
                  conf == ["invalid", "invalid", "pass", "pass"] and "DONE capacity UNRESOLVED" in status
                  and "recovery not run" in status, f"{conf} {status}")
    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "confmix", "FAKE_BADRATE": str(lo)})
    conf = [(r["rate"], r["verdict"]) for r in runs if r["kind"] == "confirm"]
    good &= check("a confirmation invalid twice plus a real fail: the fail decides, the rate steps down",
                  conf == [(lo, "invalid"), (lo, "invalid"), (lo, "pass"), (lo, "fail")] + [(down, "pass")] * 3
                  and f"DONE capacity {down} ops/s" in status, f"{conf} {status}")

    for args, name in ((["--identity", "0000000"], "an unknown freeze commit"), (["--identity", FREEZE], "a git error")):
        env = dict(os.environ, GIT_DIR="/nonexistent") if name == "a git error" else None
        p = subprocess.run([sys.executable, "bench/b2_snc.py", *args], capture_output=True, text=True, env=env)
        good &= check(f"SNC identity fails closed on {name}", p.returncode == 1 and '"identity": "failed"' in p.stdout,
                      p.stdout + p.stderr)

    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "c3"})
    fails = [r for r in runs if r["verdict"] != "pass"]
    good &= check("a run that did not drain (verify FAILED, lateness over 1 ms) fails, it is not invalid",
                  fails and fails[0]["verdict"] == "fail" and "did not drain" in fails[0]["why"]
                  and fails[1]["rate"] != fails[0]["rate"], fails[:2])

    for probes, want in (("527", "pass"), ("526", "invalid")):
        tmp = setup()
        rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "fewprobes", "FAKE_PROBES": probes})
        good &= check(f"probe count {probes} at a bisection step (minimum 527): {want}", runs[0]["verdict"] == want,
                      runs[0])

    for probes, want in (("2836", "pass"), ("2835", "invalid")):
        tmp = setup()
        rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "confprobes", "FAKE_PROBES": probes})
        conf = [r for r in runs if r["kind"] == "confirm"]
        good &= check(f"probe count {probes} at a confirmation run (minimum 2,836): {want}",
                      conf[0]["verdict"] == want and conf[0]["probed"] == int(probes), conf[:1])

    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "2611", "FAKE_MODE": "confirmfail", "FAKE_BADRATE": "2611"})
    conf = [(r["rate"], r["verdict"]) for r in runs if r["kind"] == "confirm"]
    good &= check("a confirmation step-down that would go below 2,500 confirms at 2,500",
                  conf and conf[1:] == [(2500, "pass")] * 3 and "DONE capacity 2500" in status, conf)

    tmp = setup()
    run(tmp, {"FAKE_CAP": "7000", "B2_MAX_RUNS": "2"})
    with open(f"{tmp}/s/runs.jsonl", "a") as f:
        f.write('{"kind": "bisect", "ra')
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "B2_MAX_RUNS": "1"})
    good &= check("a torn last line in runs.jsonl is dropped and that run runs again",
                  rc == 0 and len(runs) == 3 and "session exit 0" in status.splitlines()[-1], status)

    tmp = setup()
    os.makedirs(f"{tmp}/s")
    open(f"{tmp}/s/runs.jsonl", "w").write(json.dumps({"kind": "bisect", "rate": 2500, "seconds": 120, "verdict": "pass",
                                                        "wall_s": 130, "blk": {"flush_or_fua": 0}}) + "\n")
    rc, status, _ = run(tmp, {"FAKE_CAP": "7000"})
    good &= check("a recorded SNC sample without flush or FUA stops every later session", rc == 1
                  and "no flush or FUA" in status, status)

    tmp = setup()
    down = math.floor(lo / 1.05)
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_MODE": "confirmfail", "FAKE_BADRATE": str(lo)})
    first = [(r["rate"], r["verdict"]) for r in runs if r["kind"] == "confirm"]
    good &= check("confirm fail: the rate steps down 5% and three runs confirm there",
                  first == [(lo, "fail"), (down, "pass"), (down, "pass"), (down, "pass")]
                  and f"DONE capacity {down} ops/s" in status, first)

    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000"}, minutes="0")
    good &= check("pause: no run starts that would not end within the session", not runs and "PAUSED" in status, status)
    tmp2 = setup()
    _, _, whole = run(tmp2, {"FAKE_CAP": "7000"})
    for _ in range(60):
        rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "B2_MAX_RUNS": "3"})
        if "DONE" in status:
            break
    good &= check("resume: sessions continue from runs.jsonl to the same result",
                  [(r["kind"], r["rate"]) for r in runs] == [(r["kind"], r["rate"]) for r in whole]
                  and status.count("session exit") > 2, status)

    tmp = setup()
    open(f"{tmp}/sess.host.txt", "w").write("72 performance\n")
    e = dict(os.environ, B2_TEST="1", B2_LOAD=f"{tmp}/fake.py", B2_IDENTITY=f"{tmp}/ident.sh", B2_SERVER_CPUS="0",
             FAKE_STATE=f"{tmp}/state", FAKE_CAP="7000", FAKE_MODE="hang")
    p = subprocess.Popen([sys.executable, "bench/b2.py", "restate", f"{tmp}/s", "--session", f"{tmp}/sess"], env=e)
    for _ in range(100):
        if os.path.exists(f"{tmp}/state/pid"):
            break
        time.sleep(0.1)
    p.terminate()
    p.wait(30)
    alive = False
    for name in ("pid", "srv"):
        pid = int(open(f"{tmp}/state/{name}").read())
        alive |= os.path.exists(f"/proc/{pid}") and open(f"/proc/{pid}/stat").read().split()[2] != "Z"
    status = open(f"{tmp}/s/report/status.txt").read()
    good &= check("SIGTERM: the run in progress and a server in its own session are killed, not recorded, and the sampler told to stop",
                  p.returncode == 143 and not alive and "STOPPED" in status and not os.path.exists(f"{tmp}/s/runs.jsonl")
                  and os.path.exists(f"{tmp}/sess/stop"), status)

    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "FAKE_IDENT_RC": "1"})
    good &= check("identity mismatch stops before any run", rc == 1 and not runs and "identity" in status, status)
    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000"}, host=False)
    good &= check("no host.txt stops before any run", rc == 1 and not runs and "host.txt" in status, status)
    tmp = setup()
    rc, status, runs = run(tmp, {"FAKE_CAP": "7000", "RESTATE_DEFAULT_NUM_PARTITIONS": "8"})
    good &= check("stray RESTATE_* stops before any run", rc == 1 and not runs, status)
    sys.path.insert(0, "bench")
    import b2
    base = {"errors": 0, "overloaded": 0, "rejected": 0, "drained": "yes", "in_flight": 0, "owed": 0, "probed": 600,
            "misses": 0, "verify": "ok", "ops": 300000}
    cases = ((dict(base, errors=7, probed=588), 1, "fail"), (dict(base, probed=588), 0, "invalid"),
             (dict(base, probed=588, misses=10), 0, "invalid"), (dict(base, misses=7), 0, "fail"),
             ({"drained": "no"}, 1, "fail"), (dict(base, verify="FAILED"), 1, "invalid"), (base, 0, "pass"))
    got = [b2.judge(r, 600, rc)[0] for r, rc, _ in cases]
    good &= check("amended minimums: 527 per bisection step, 2,836 per confirmation; the window still targets 3,000",
                  (b2.STEP_MIN, b2.CONFIRM_MIN, b2.N_MIN) == (527, 2836, 3000)
                  and b2.judge(dict(base, probed=2836, misses=28), b2.CONFIRM_MIN, 0)[0] == "pass"
                  and b2.judge(dict(base, probed=2836, misses=29), b2.CONFIRM_MIN, 0)[0] == "fail"
                  and b2.judge(dict(base, probed=2835), b2.CONFIRM_MIN, 0)[0] == "invalid", "")
    good &= check("amended kill: aim 130 s, accept 120 to 140 s", (b2.KILL_AT, b2.LOADED) == (130, (120, 140)), "")
    good &= check("failures that do not depend on probes decide before the probe minimum; undrained without a "
                  "verify line fails", got == [w for *_, w in cases], got)
    runs = [{"kind": "bisect", "create_s": 100.0}, {"kind": "confirm", "create_s": 104.0},
            {"kind": "recover", "verdict": "invalid", "loaded_s": 141.0, "aim_create_s": 102.0}]
    own = runs[:2] + [dict(runs[2], create_s=95.0)]
    good &= check("a recovery retry aims with the median creation plus the start-up delay the miss showed",
                  b2.kill_create_s(runs[:2]) == 104.0 and b2.kill_create_s(runs) == 91.0
                  and b2.kill_create_s(own) == 100.0 + 91.0 - 95.0, (b2.kill_create_s(runs), b2.kill_create_s(own)))
    tmp = setup()
    open(f"{tmp}/runs.jsonl", "wb").write(b'{"a": 1}\n\xff\xfe{"b')
    got = b2.load_runs(f"{tmp}/runs.jsonl")
    good &= check("a torn last line with bytes that are not UTF-8 is cut off", got == [{"a": 1}]
                  and open(f"{tmp}/runs.jsonl", "rb").read() == b'{"a": 1}\n', got)

    def prep(*a):
        p = subprocess.run(["bash", "bench/root_prep.sh", *a], capture_output=True, text=True)
        return p.returncode, p.stderr.strip()
    got = [prep("/srv/snc-data/dc1-b2-snc-sSat", "Dec", "5", "11:10:12", "PM", "UTC", "2026", "SNC"),
           prep("/srv/snc-data/dc1-b2-snc-s", "Dec"), prep("/tmp/x-s", "SNC"), prep()]
    good &= check("root_prep rejects a session prefix or sampler IDs split from a lost date format, before any root "
                  "work, and appends the time itself to a prefix ending in -s",
                  [g[0] for g in got] == [2] * 4 and got[0][1].startswith("bad session prefix")
                  and got[1][1] == "bad sampler ID: 'Dec'" and got[2][1].startswith("bad session prefix")
                  and not os.path.exists("/srv/snc-data/dc1-b2-snc-sSat.host.txt"), got)

    import shutil
    for t in TMPS:
        shutil.rmtree(t, ignore_errors=True)
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
