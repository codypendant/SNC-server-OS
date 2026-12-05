#!/usr/bin/env python3
"""B2 capacity at SLO on full settlement (bench/results/dc1-trackb/CRITERIA.md, B2 and Shared), for one system:
snc (Profile A), restate (RS-02) or outbox (OB-02). Resumable: every finished run is a line in SCRATCH/runs.jsonl,
and the next step follows from those lines alone, so a session can stop between runs and the next one goes on.

Procedure (the frozen rules, plus the runner choices marked RC, which Codex reviews before any decisive run):
  bisection   120 s steps, at least 527 probes (amendment A1); RC: start at 2,500 (the low-rate floor; a fail there means
              "below 2,500"), double until a step fails, then bisect geometrically until hi/lo <= 1.05
  confirm     three runs at the bisected rate, T = max(120, 3,000 / (0.002 R)) s, capped at 600, at least 2,836
              probes each (amendment A1); all three pass
              gives the capacity. RC: if one fails, the rate steps down 5% (not below 2,500) and three runs
              confirm there
  recovery    one run at 80% of the capacity, bench/b2_recover.py; none when no capacity was measured (below
              2,500 or UNRESOLVED): not comparable. A harness failure is invalid and reruns once
  a run passes iff misses <= floor(0.01 n), zero errors, rejections <= 0.1% of ops, work owed plus in flight at
              the end <= 8,192, it drained, and the conservation check passed
  invalid     no parsable result, a failed conservation check on a drained run, fewer probes than the minimum, or a
              nonzero exit whose measures do not fail (a harness failure); rerun once, twice invalid counts as
              failing (CRITERIA.md, invalid runs). A run that did not drain fails. Issue lateness is recorded only
  UNRESOLVED  a twice-invalid run whose passing would change the capacity ends the search with no capacity

Everything stays under SCRATCH: runs.jsonl, the run directories, and report/ (status.txt, each run's output and
server log, identity and host records), which the card copies to the results branch after each session (files in
the checkout during a run would make identity.py report it dirty). A session stops before a run that would not end
within --minutes; SIGTERM stops it between or during runs (a run cut short is not recorded and runs again).
Usage: b2.py SYSTEM SCRATCH --session P [--minutes M]   (P: the session's bench/root_prep.sh prefix)
The B2_* overrides are honoured only with B2_TEST=1 (tests/test_b2.py).
"""
import json
import math
import os
import re
import shutil
import signal
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TEST = os.environ.get("B2_TEST") == "1"
SERVER = os.environ.get("B2_SERVER_CPUS") if TEST else None
SERVER = SERVER or "2,4,6,8,10,12,14,16"
CLIENT = (os.environ.get("B2_CLIENT_CPUS") if TEST else None) or "18,20,22,24,26,28,30,32"
OBJECTS = (os.environ.get("B2_OBJECTS") if TEST else None) or "1000000"
FLOOR, SLO_US, GRACE_US, PCT, N_MIN, BACKLOG = 2500, 10000, 1000, 0.2, 3000, 8192
STEP_MIN, CONFIRM_MIN = 527, 2836
CONFIG = {"restate": "RS-02", "outbox": "OB-02"}
PGBIN = "/usr/lib/postgresql/18/bin"
FREEZE = "833ef22"
INVALID2 = "fail (invalid twice)"
KILL_AT, LOADED = 130, (120, 140)


def window(rate):
    return min(600, max(120, math.ceil(N_MIN / (PCT / 100 * rate))))


def tuning(system):
    (c,) = [c for b in ("restate", "postgres-outbox") for c in json.load(open(
        os.path.join(ROOT, "bench/results/dc1-trackb/tuning.json")))[b] if c["id"] == CONFIG[system]]
    return c


def env_for(system):
    env = dict(os.environ)
    if system == "restate":
        for k, v in tuning(system)["settings"].items():
            env["RESTATE_" + k.upper().replace("-", "_")] = str(v)
    elif system == "outbox":
        c = tuning(system)
        env["PG_SETTINGS"] = json.dumps(c["settings"], separators=(",", ":"))
        env["PG_OUTBOX"] = f"{c['workers']},{c['batch']},{c['idle_ms']}"
    return env


def command(system, d, rate, seconds):
    common = ["--threads", "8", "--depth", "1024", "--objects", OBJECTS, "--rate", str(rate), "--warmup", "10",
              "--seconds", str(seconds), "--drain-s", "10", "--transfer", "100", "--start-balance", str(10 ** 12),
              "--verify", "--probe-pct", str(PCT), "--probe-slo-us", str(SLO_US), "--probe-grace-us", str(GRACE_US),
              "--probe-accounts", "1024", "--cpus", CLIENT]
    if TEST and os.environ.get("B2_LOAD"):
        return [os.environ["B2_LOAD"], system, d, *common]
    if system == "snc":
        return ["python3", os.path.join(ROOT, "bench/b2_snc.py"), d, *common, "--xfer-local", "0"]
    if system == "restate":
        return ["python3", "bench/durability/restate.py", "load", "bench/restate", "build/resp_bench", f"{d}/acks",
                "--conns", str(tuning(system)["conns"]), *common]
    return ["python3", "bench/durability/pg.py", "load", PGBIN, "build/resp_bench", f"{d}/acks",
            "--conns", str(tuning(system)["conns"]), *common]


def num(pattern, text, cast=int):
    m = re.search(pattern, text, re.M)
    return cast(m.group(1)) if m else None


def parse(text, rate, seconds):
    """The measures of one run from net_bench's or resp_bench's output."""
    r = {"errors": num(r"^\s*ops/s \S+\s+errors (\d+)", text), "overloaded": num(r"overloaded (\d+)", text) or 0,
         "rejected": num(r"^\s*rejected (\d+)", text), "drained": num(r"^\s*drained (yes|no)", text, str),
         "in_flight": num(r"in_flight_at_end (\d+)", text), "issued": num(r"issued_by_end (\d+)", text),
         "lateness_p99_ns": num(r"lateness (?:ns\s+p50 \S+\s+)?p99 ([\d.]+)", text, float),
         "probed": num(r"^probe: .*probed (\d+)", text), "misses": num(r"^probe: .*misses (\d+)", text),
         "skipped": num(r"^probe: .*skipped (\d+)", text), "verify": num(r"^\s*verify: .*: (\w+)$", text, str),
         "ops": num(r"completed_in_window (\d+)", text), "create_s": num(r"^load: \d+ objects in ([\d.]+)s", text, float),
         "debit_p99_ns": num(r"^\s*transfer latency ns\s+n \d+\s+p50 \S+\s+p95 \S+\s+p99 (\d+)", text)
         or num(r"^\s*total latency ns\s+n \d+\s+p50 \S+\s+p95 \S+\s+p99 (\d+)", text)}
    if "remaining_unissued" in text:
        # net_bench reports skipped probes apart from probed; resp_bench counts them as probed misses.
        r["probed"], r["misses"] = (r["probed"] or 0) + (r["skipped"] or 0), (r["misses"] or 0) + (r["skipped"] or 0)
        r["owed"] = num(r"end_backlog (\d+)", text)
    elif r["issued"] is not None:
        r["owed"] = max(0, rate * (10 + seconds) - r["issued"])
    return r


def judge(r, min_probes, rc):
    """('pass' | 'fail' | 'invalid', why). A nonzero exit is never a pass: a run whose own measures fail is a
    workload failure; otherwise the exit is the harness's and the run is invalid."""
    v, why = measures(r, min_probes)
    if rc and v != "fail":
        return "invalid", f"harness: exit {rc}" + (f"; {why}" if why else "")
    return v, why


def measures(r, min_probes):
    """Failures that do not depend on the probes decide first; then conservation and the probe minimum; then misses."""
    if r.get("drained") == "no":
        return "fail", "did not drain"
    need = ("errors", "rejected", "drained", "in_flight", "owed", "probed", "misses", "verify", "ops")
    if any(r.get(k) is None for k in need):
        return "invalid", "no parsable result"
    why = [w for w, bad in (
        (f"errors {r['errors'] + r['overloaded']}", r["errors"] + r["overloaded"] > 0),
        (f"rejected {r['rejected']} > 0.1%", r["rejected"] * 1000 > r["ops"]),
        (f"backlog {r['owed'] + r['in_flight']} > {BACKLOG}", r["owed"] + r["in_flight"] > BACKLOG)) if bad]
    if why:
        return "fail", "; ".join(why)
    if r["verify"] != "ok":
        return "invalid", "conservation check failed"
    if r["probed"] < min_probes:
        return "invalid", f"{r['probed']} probes < {min_probes}"
    if r["misses"] > r["probed"] // 100:
        return "fail", f"misses {r['misses']} > {r['probed'] // 100}"
    return "pass", ""


def plan(runs):
    """The next run (kind, rate, seconds), or ('done', capacity or None, why)."""
    def steps(kind, rate):
        """Settled verdicts at (kind, rate): one per rep, an invalid rerun once."""
        out, tries = [], 0
        for x in (x for x in runs if x["kind"] == kind and x["rate"] == rate):
            tries += 1
            if x["verdict"] != "invalid":
                out.append(x["verdict"])
                tries = 0
            elif tries == 2:
                out.append(INVALID2)
                tries = 0
        return out, tries

    lo = hi = None
    rate = FLOOR
    while True:
        v, _ = steps("bisect", rate)
        if not v:
            return "bisect", rate, 120
        if v[-1] == INVALID2:
            return "done", None, f"UNRESOLVED: the bisection step at {rate} ops/s was invalid twice"
        if v[-1] == "pass":
            lo = rate
        else:
            hi = rate
            if rate == FLOOR:
                return "done", None, "the bisection step at 2,500 failed (" + v[-1] + ")"
        if hi is None:
            rate = lo * 2
        elif hi / lo > 1.05:
            rate = round(math.sqrt(lo * hi))
        else:
            break
    c = lo
    while c >= FLOOR:
        v, _ = steps("confirm", c)
        if "fail" in v:
            c = FLOOR if c > FLOOR and c / 1.05 < FLOOR else math.floor(c / 1.05)
            continue
        if len(v) < 3:
            return "confirm", c, window(c)
        if INVALID2 in v:
            return "done", None, f"UNRESOLVED: a confirmation run at {c} ops/s was invalid twice, the others passed"
        return "done", c, "three confirmation runs passed"
    return "done", None, "no rate from the bisected one down to 2,500 confirmed"


def create_s(runs):
    """The median account creation time of the earlier runs, for the recovery run's kill time."""
    xs = sorted(x["create_s"] for x in runs if x.get("create_s"))
    return xs[len(xs) // 2] if xs else 0


def kill_create_s(runs):
    """The creation time the recovery kill aims with: the earlier runs' median, plus the fixed start-up delay a missed
    attempt showed beyond its own creation time (that attempt's creation alone, when it was not reported)."""
    miss = [x for x in runs if x["kind"] == "recover" and x.get("loaded_s") and x.get("aim_create_s") is not None]
    if not miss:
        return create_s(runs)
    delay = miss[-1]["aim_create_s"] + KILL_AT - miss[-1]["loaded_s"]
    own = miss[-1].get("create_s")
    return create_s(runs) + delay - own if own else delay


def recovery(runs, capacity):
    """The recovery run's rate, 80% of the capacity, or None when done or when no capacity was measured."""
    tries = [x for x in runs if x["kind"] == "recover"]
    if capacity is None or any(x["verdict"] != "invalid" for x in tries) or len(tries) >= 2:
        return None
    return math.floor(0.8 * capacity)


def identity(system, report):
    """Fails closed: identity.py --config for a baseline; for SNC, the engine and clients unchanged since the
    freeze commit, and the binaries' hashes."""
    if TEST and os.environ.get("B2_IDENTITY"):
        cmd = [os.environ["B2_IDENTITY"], system]
    elif system == "snc":
        cmd = ["python3", os.path.join(ROOT, "bench/b2_snc.py"), "--identity", FREEZE]
    else:
        cmd = ["python3", "bench/identity.py", "restate" if system == "restate" else "postgres",
               "bench/restate" if system == "restate" else PGBIN, "--config", CONFIG[system]]
    p = subprocess.run(cmd, capture_output=True, text=True, env=env_for(system))
    open(f"{report}/identity-{time.strftime('%Y%m%dT%H%M%S', time.gmtime())}.json", "w").write(p.stdout + p.stderr)
    return p.returncode == 0


class Stopped(Exception):
    pass


def descendants(pid):
    kids = {}
    for p in os.listdir("/proc"):
        if p.isdigit():
            try:
                kids.setdefault(int(open(f"/proc/{p}/stat").read().rsplit(")", 1)[1].split()[1]), []).append(int(p))
            except (OSError, ValueError, IndexError):
                pass
    out, todo = [], [pid]
    while todo:
        for k in kids.get(todo.pop(), []):
            out.append(k)
            todo.append(k)
    return out


def kill_tree(pid):
    """SIGKILL pid and everything under it, including servers the harness started in sessions of their own."""
    for q in [pid] + descendants(pid):
        try:
            os.kill(q, signal.SIGKILL)
        except ProcessLookupError:
            pass


def load_runs(path):
    """The recorded runs; a torn last line (power loss mid-write) is cut off the file and that run runs again."""
    if not os.path.exists(path):
        return []
    data = open(path, "rb").read()
    keep = data[:data.rfind(b"\n") + 1]
    if keep != data:
        with open(path, "r+b") as f:
            f.truncate(len(keep))
    return [json.loads(x) for x in keep.decode().splitlines()]


def record(path, rec):
    with open(path, "a") as f:
        f.write(json.dumps(rec) + "\n")
        f.flush()
        os.fsync(f.fileno())


def main():
    system, s = sys.argv[1:3]
    session = sys.argv[sys.argv.index("--session") + 1]
    minutes = float(sys.argv[sys.argv.index("--minutes") + 1]) if "--minutes" in sys.argv else 60
    if system not in ("snc", "restate", "outbox"):
        sys.exit(f"unknown system {system}")
    deadline = time.time() + 60 * minutes
    report, runs_path = f"{s}/report", f"{s}/runs.jsonl"
    os.makedirs(report, exist_ok=True)
    status = open(f"{report}/status.txt", "a")

    def say(line):
        status.write(line + "\n")
        status.flush()

    child = []

    def finish(rc):
        for p in child:
            if p.poll() is None:
                kill_tree(p.pid)
                p.wait()
        say(f"session exit {rc}")
        status.close()
        os.makedirs(session, exist_ok=True)
        open(f"{session}/stop", "w").close()
        sys.exit(rc)

    def term(*_):
        raise Stopped

    signal.signal(signal.SIGTERM, term)
    try:
        session_runs(system, s, session, deadline, report, runs_path, say, child, finish)
    except Stopped:
        say("STOPPED by SIGTERM")
        finish(143)
    except Exception as e:
        say(f"INCOMPLETE: {type(e).__name__}: {e}")
        finish(1)


def session_runs(system, s, session, deadline, report, runs_path, say, child, finish):
    say(f"session {time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())} {system} {CONFIG.get(system, 'Profile A')}")
    host = f"{session}.host.txt"
    if not os.path.exists(host):
        say(f"INCOMPLETE: no {host} (run bench/root_prep.sh first)")
        finish(1)
    shutil.copy(host, f"{report}/host-{os.path.basename(session)}.txt")
    if any(k.startswith(("RESTATE_", "PG_SETTINGS", "PG_OUTBOX")) for k in os.environ):
        say("INCOMPLETE: RESTATE_* or PG_* already set in the environment")
        finish(1)
    if not identity(system, report):
        say("INCOMPLETE: identity or effective configuration differs")
        finish(1)
    runs = load_runs(runs_path)
    if any(x.get("blk") and not x["blk"]["flush_or_fua"] for x in runs):
        say("INCOMPLETE: SNC's blktrace sample showed no flush or FUA request; the gate failed, no more runs")
        finish(1)
    last = runs[-1]["wall_s"] - runs[-1]["seconds"] if runs else 300
    cap = int(os.environ.get("B2_MAX_RUNS", 0)) if TEST else 0
    done = 0
    while True:
        step = plan(runs)
        if step[0] == "done":
            rate = recovery(runs, step[1])
            if rate is None:
                rec = [x for x in runs if x["kind"] == "recover"]
                cap_text = step[1] if step[1] else "UNRESOLVED" if step[2].startswith("UNRESOLVED") else "below 2,500"
                rec_text = (f"recovery at {rec[-1]['rate']} ops/s: "
                            f"{INVALID2 if len(rec) == 2 and rec[-1]['verdict'] == 'invalid' else rec[-1]['verdict']} {rec[-1]['why']}" if rec else
                            "recovery not run: no capacity was measured, so 80% of it is undefined (not comparable)")
                say(f"DONE capacity {cap_text} ops/s: {step[2]}; {rec_text}")
                finish(0)
            step = ("recover", rate, 120)
        kind, rate, seconds = step
        # recovery: 150 s load, 10 s drain, up to 600 s to settle, the judge, plus account creation
        need = 820 + create_s(runs) if kind == "recover" else last + seconds
        if time.time() + need > deadline or (cap and done == cap):
            say(f"PAUSED before {kind} {rate} ops/s ({seconds} s): it would not end within the session")
            finish(0)
        d = f"{s}/run{len(runs) + 1:03d}-{kind}-{rate}-{time.strftime('%H%M%S', time.gmtime())}"
        os.makedirs(f"{d}/mnt")
        env = dict(env_for(system), DLW_MNT=f"{d}/mnt")
        blk = system == "snc" and not any(x.get("blk") for x in runs)
        if blk:
            os.makedirs(f"{session}/SNC", exist_ok=True)
        t0 = time.time()
        with open(f"{report}/{os.path.basename(d)}.txt", "w") as f:
            cmd = command(system, d, rate, seconds) if kind != "recover" else (
                [os.environ["B2_RECOVER"], system, d, str(rate), str(kill_create_s(runs))] if TEST and os.environ.get("B2_RECOVER") else
                ["python3", os.path.join(ROOT, "bench/b2_recover.py"), system, d, str(rate), str(kill_create_s(runs))])
            p = subprocess.Popen(["taskset", "-c", SERVER, *cmd], stdout=f, stderr=subprocess.STDOUT, env=env,
                                 start_new_session=True)
            child[:] = [p]
            if blk:
                time.sleep(float(os.environ.get("B2_BLK_DELAY", 20)) if TEST else 20)
                open(f"{session}/SNC/blk.go", "w").close()
            rc = p.wait()
        wall = time.time() - t0
        for log in ("server.log",):
            if os.path.exists(f"{d}/{log}"):
                shutil.copy(f"{d}/{log}", f"{report}/{os.path.basename(d)}.{log}")
        text = open(f"{report}/{os.path.basename(d)}.txt").read()
        if kind == "recover":
            r = json.loads(next((x for x in text.splitlines() if x.startswith('{"recovery"')), '{"recovery": null}'))
            mark = next((json.loads(x) for x in text.splitlines() if x.startswith('{"mark_ns"')), None)
            verdict = "pass" if rc == 0 else "invalid" if rc == 2 or not r.get("recovery") else "fail"
            why = "" if rc == 0 else str(r.get("recovery") or r.get("why")) + (f"; judge bad {mark['bad']}" if mark else "")
            r["judge"] = mark
        else:
            r = parse(text, rate, seconds)
            verdict, why = judge(r, STEP_MIN if kind == "bisect" else CONFIRM_MIN, rc)
        rec = {"kind": kind, "rate": rate, "seconds": seconds, "rc": rc, "verdict": verdict, "why": why,
               "wall_s": round(wall), "at": time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()), **r}
        if blk:
            for _ in range(60):
                if os.path.exists(f"{session}/SNC/blk.done"):
                    break
                time.sleep(1)
            sample = f"{session}/SNC/blk.txt"
            if not os.path.exists(sample):
                say("INCOMPLETE: no blktrace sample for SNC's first R640 run (is blk_sample.sh running as root?)")
                finish(1)
            shutil.copy(sample, f"{report}/blk-SNC.txt")
            flush = num(r"^flush_or_fua (\d+)", open(sample).read()) or 0
            rec["blk"] = {"flush_or_fua": flush}
            if flush == 0:
                record(runs_path, rec)
                say("INCOMPLETE: SNC's blktrace sample shows no flush or FUA request")
                finish(1)
        runs.append(rec)
        record(runs_path, rec)
        say(f"{kind} {rate} ops/s {seconds} s: {verdict}{' (' + why + ')' if why else ''}  rc {rc}  "
            f"probed {r.get('probed')} misses {r.get('misses')}")
        last = wall - seconds
        done += 1

if __name__ == "__main__":
    main()
