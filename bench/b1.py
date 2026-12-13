#!/usr/bin/env python3
"""B1 capacity at SLO (bench/results/dc1-trackb/CRITERIA.md, B1 and Shared) for one system at one gated point:
snc (Profile A, net_bench) or postgres (one PG entry of tuning.json, resp_bench --pg), at point 0 (50% reads, 50%
deposits) or 20 (40% reads, 40% deposits, 20% transfers). Resumable as bench/b2.py: every finished run is a line in
SCRATCH/runs.jsonl, and the next step follows from those lines alone.

Procedure: bench/b2.py's bisection and confirmation (b2.plan: start at the 2,500 floor, double, bisect to 5%, three
confirmation runs, step down 5% on a failed one; T = max(120, 3,000 / (0.002 R)) s, capped at 600), with B1's SLOs:
  a run passes iff read and deposit p99 <= 1 ms, zero errors, rejections <= 0.1% of ops, work owed plus in flight at
              the end <= 8,192, it drained, the conservation check passed, and at point 20, misses <= floor(0.01 n)
              of the settlement probes (SLO 2 ms, grace 200 us, 0.2% of operations, so 1% of transfers)
  invalid     as in bench/b2.py, and at point 20 (plan 4.1) more than 1% of probes skipped, probe reads more than 5%
              from 0.2% of offered operations, or fewer than 527 probes at a bisection step or 2,836 at a
              confirmation run (amendment A3); rerun once, twice invalid counts as failing, UNRESOLVED
              if its passing would change the capacity
There is no recovery run in B1.
Usage: b1.py SYSTEM POINT SCRATCH --session P [--config PG-NN] [--minutes M] [--peer OTHER_SCRATCH]
--peer: the other system's finished search at this point; confirmation runs then last at least the window it needs,
so both systems share the largest T (CRITERIA.md Shared, Window).
The B1_* overrides are honoured only with B1_TEST=1 (tests/test_b1.py).
"""
import json
import os
import shutil
import signal
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "bench"))
import b2  # noqa: E402

TEST = os.environ.get("B1_TEST") == "1"
SERVER = (os.environ.get("B1_SERVER_CPUS") if TEST else None) or "2,4,6,8,10,12,14,16"
CLIENT = (os.environ.get("B1_CLIENT_CPUS") if TEST else None) or "18,20,22,24,26,28,30,32"
OBJECTS = (os.environ.get("B1_OBJECTS") if TEST else None) or "1000000"
SLO_NS, PROBE_SLO_US, PROBE_GRACE_US, PROBE_PCT, PROBE_SHARE = 1_000_000, 2000, 200, 1.0, 0.002
STEP_MIN, CONFIRM_MIN = 527, 2836
POINTS = {"0": ["--transfer", "0", "--reads", "50"], "20": ["--transfer", "20", "--reads", "50"]}


def tuning(config):
    (c,) = [c for c in json.load(open(os.path.join(ROOT, "bench/results/dc1-trackb/tuning.json")))["postgres-b1"]
            if c["id"] == config]
    return c


def env_for(system, config):
    env = dict(os.environ)
    if system == "postgres":
        env["PG_SETTINGS"] = json.dumps(tuning(config)["settings"], separators=(",", ":"))
    return env


def command(system, point, config, d, rate, seconds):
    common = ["--threads", "8", "--depth", "1024", "--objects", OBJECTS, "--rate", str(rate), "--warmup", "10",
              "--seconds", str(seconds), "--drain-s", "10", *POINTS[point], "--start-balance", str(10 ** 12),
              "--verify", "--cpus", CLIENT]
    if point == "20":
        common += ["--probe-pct", str(PROBE_PCT), "--probe-slo-us", str(PROBE_SLO_US), "--probe-grace-us",
                   str(PROBE_GRACE_US), "--probe-accounts", "1024"]
    if system == "snc":
        common += ["--xfer-local", "-1"] if point == "20" else []
    else:
        common = ["--conns", str(tuning(config)["conns"]), *common]
    if TEST and os.environ.get("B1_LOAD"):
        return [os.environ["B1_LOAD"], system, d, *common]
    if system == "snc":
        return ["python3", os.path.join(ROOT, "bench/b2_snc.py"), d, *common]
    return ["python3", "bench/durability/pg.py", "load", b2.PGBIN, "build/resp_bench", f"{d}/acks", *common]


def parse(text, rate, seconds):
    r = b2.parse(text, rate, seconds)
    r["reads"], r["offered"] = b2.num(r"^probe: .*\breads (\d+)", text), rate * seconds
    for k in ("read", "deposit"):
        r[f"{k}_p99_ns"] = b2.num(rf"^\s*{k} latency ns\s+n \d+\s+p50 \S+\s+p95 \S+\s+p99 (\d+)", text)
    return r


def judge(r, point, min_probes, rc):
    v, why = measures(r, point, min_probes)
    if rc and v != "fail":
        return "invalid", f"harness: exit {rc}" + (f"; {why}" if why else "")
    return v, why


def measures(r, point, min_probes):
    if r.get("drained") == "no":
        return "fail", "did not drain"
    need = ("errors", "rejected", "drained", "in_flight", "owed", "verify", "ops", "read_p99_ns", "deposit_p99_ns",
            *(("probed", "misses", "skipped", "reads") if point == "20" else ()))
    if any(r.get(k) is None for k in need):
        return "invalid", "no parsable result"
    why = [w for w, bad in (
        (f"errors {r['errors'] + r['overloaded']}", r["errors"] + r["overloaded"] > 0),
        (f"rejected {r['rejected']} > 0.1%", r["rejected"] * 1000 > r["ops"]),
        (f"backlog {r['owed'] + r['in_flight']} > {b2.BACKLOG}", r["owed"] + r["in_flight"] > b2.BACKLOG),
        (f"read p99 {r['read_p99_ns']} ns > 1 ms", r["read_p99_ns"] > SLO_NS),
        (f"deposit p99 {r['deposit_p99_ns']} ns > 1 ms", r["deposit_p99_ns"] > SLO_NS)) if bad]
    if why:
        return "fail", "; ".join(why)
    if r["verify"] != "ok":
        return "invalid", "conservation check failed"
    if point == "20":
        want = PROBE_SHARE * r["offered"]
        why = [w for w, bad in (
            (f"skipped {r['skipped']} > 1% of {r['probed']} probes", r["skipped"] * 100 > r["probed"]),
            (f"probe reads {r['reads']} more than 5% from {want:.0f}", abs(r["reads"] - want) > 0.05 * want),
            (f"{r['probed']} probes < {min_probes}", r["probed"] < min_probes)) if bad]
        if why:
            return "invalid", "; ".join(why)
        if r["misses"] > r["probed"] // 100:
            return "fail", f"misses {r['misses']} > {r['probed'] // 100}"
    return "pass", ""


def identity(system, config, report):
    if TEST and os.environ.get("B1_IDENTITY"):
        cmd = [os.environ["B1_IDENTITY"], system]
    elif system == "snc":
        cmd = ["python3", os.path.join(ROOT, "bench/b2_snc.py"), "--identity", b2.FREEZE]
    else:
        cmd = ["python3", "bench/identity.py", "postgres", b2.PGBIN, "--config", config]
    p = subprocess.run(cmd, capture_output=True, text=True, env=env_for(system, config))
    open(f"{report}/identity-{time.strftime('%Y%m%dT%H%M%S', time.gmtime())}.json", "w").write(p.stdout + p.stderr)
    return p.returncode == 0


def sha256(path):
    import hashlib
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


class Stopped(Exception):
    pass


def main():
    system, point, s = sys.argv[1:4]
    arg = lambda k, d=None: sys.argv[sys.argv.index(k) + 1] if k in sys.argv else d  # noqa: E731
    session, config, minutes = arg("--session"), arg("--config"), float(arg("--minutes", 60))
    peer = arg("--peer")
    if system not in ("snc", "postgres") or point not in POINTS or not session:
        sys.exit("usage: b1.py snc|postgres 0|20 SCRATCH --session P [--config PG-NN] [--minutes M] "
                 "[--peer OTHER]")
    if (system == "postgres") != bool(config):
        sys.exit("--config PG-NN is required for postgres and refused for snc")
    if config:
        try:
            tuning(config)
        except ValueError:
            sys.exit(f"{config} is not a postgres-b1 entry of tuning.json")
    deadline = time.time() + 60 * minutes
    report, runs_path = f"{s}/report", f"{s}/runs.jsonl"
    os.makedirs(report, exist_ok=True)
    status = open(f"{report}/status.txt", "a")
    child = []

    def say(line):
        status.write(line + "\n")
        status.flush()

    def finish(rc):
        for p in child:
            if p.poll() is None:
                b2.kill_tree(p.pid)
                p.wait()
        say(f"session exit {rc}")
        sys.exit(rc)

    def term(*_):
        raise Stopped

    signal.signal(signal.SIGTERM, term)
    try:
        session_runs(system, point, config, s, session, deadline, report, runs_path, say, child, finish, peer)
    except Stopped:
        say("STOPPED by SIGTERM")
        finish(143)
    except Exception as e:
        say(f"INCOMPLETE: {type(e).__name__}: {e}")
        finish(1)


def peer_window(system, point, peer):
    """The confirmation window the other system's finished search needs at this point (CRITERIA.md Shared, Window:
    the same T for every system at a point), or None if PEER is not such a search."""
    path = f"{peer}/runs.jsonl"
    runs = [json.loads(x) for x in open(path)] if os.path.exists(path) else []
    step = b2.plan(runs)
    other = {"snc", "postgres"} - {system}
    if not runs or any(x["system"] not in other or x["point"] != point for x in runs) \
            or len({x.get("config") for x in runs}) != 1 or step[0] != "done" or not step[1]:
        return None
    return b2.window(step[1])


def session_runs(system, point, config, s, session, deadline, report, runs_path, say, child, finish, peer=None):
    say(f"session {time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())} {system} {config or 'Profile A'} point {point}"
        f"  b1.py sha256 {sha256(os.path.abspath(__file__))}")
    host = f"{session}.host.txt"
    if not os.path.exists(host):
        say(f"INCOMPLETE: no {host} (run bench/root_prep.sh first)")
        finish(1)
    shutil.copy(host, f"{report}/host-{os.path.basename(session)}.txt")
    if any(k.startswith(("PG_SETTINGS", "PG_OUTBOX", "RESTATE_")) for k in os.environ):
        say("INCOMPLETE: PG_* or RESTATE_* already set in the environment")
        finish(1)
    if not identity(system, config, report):
        say("INCOMPLETE: identity or effective configuration differs")
        finish(1)
    runs = b2.load_runs(runs_path)
    if any(x.get("system", system) != system or x.get("point", point) != point or x.get("config") != config
           for x in runs):
        say("INCOMPLETE: runs.jsonl holds runs of another system, point or configuration")
        finish(1)
    shared = peer and peer_window(system, point, peer)
    if peer and not shared:
        say(f"INCOMPLETE: {peer} is not a finished search of the other system at point {point}")
        finish(1)
    if shared:
        say(f"confirmation window at least {shared} s, from {peer}")
        if any(x["kind"] == "confirm" and x["seconds"] < shared for x in runs):
            say(f"INCOMPLETE: runs.jsonl holds confirmation runs shorter than {shared} s; rerun the confirmations in a "
                "new scratch holding only the bisection records")
            finish(1)
    last = runs[-1]["wall_s"] - runs[-1]["seconds"] if runs else 300
    cap = int(os.environ.get("B1_MAX_RUNS", 0)) if TEST else 0
    done = 0
    while True:
        step = b2.plan(runs)
        if step[0] == "done":
            text = step[1] if step[1] else "UNRESOLVED" if step[2].startswith("UNRESOLVED") else "below 2,500"
            say(f"DONE capacity {text} ops/s: {step[2]}")
            finish(0)
        kind, rate, seconds = step
        if kind == "confirm" and shared:
            seconds = max(seconds, shared)
        if time.time() + last + seconds > deadline or (cap and done == cap):
            say(f"PAUSED before {kind} {rate} ops/s ({seconds} s): it would not end within the session")
            finish(0)
        d = f"{s}/run{len(runs) + 1:03d}-{kind}-{rate}-{time.strftime('%H%M%S', time.gmtime())}"
        os.makedirs(f"{d}/mnt")
        t0 = time.time()
        with open(f"{report}/{os.path.basename(d)}.txt", "w") as f:
            p = subprocess.Popen(["taskset", "-c", SERVER, *command(system, point, config, d, rate, seconds)],
                                 stdout=f, stderr=subprocess.STDOUT, env=dict(env_for(system, config),
                                                                              DLW_MNT=f"{d}/mnt"),
                                 start_new_session=True)
            child[:] = [p]
            rc = p.wait()
        wall = time.time() - t0
        if os.path.exists(f"{d}/server.log"):
            shutil.copy(f"{d}/server.log", f"{report}/{os.path.basename(d)}.server.log")
        r = parse(open(f"{report}/{os.path.basename(d)}.txt").read(), rate, seconds)
        verdict, why = judge(r, point, STEP_MIN if kind == "bisect" else CONFIRM_MIN, rc)
        rec = {"system": system, "point": point, "config": config, "kind": kind, "rate": rate, "seconds": seconds,
               "rc": rc, "verdict": verdict, "why": why, "wall_s": round(wall),
               "at": time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()), **r}
        runs.append(rec)
        b2.record(runs_path, rec)
        say(f"{kind} {rate} ops/s {seconds} s: {verdict}{' (' + why + ')' if why else ''}  rc {rc}  "
            f"read p99 {r.get('read_p99_ns')} deposit p99 {r.get('deposit_p99_ns')}  "
            f"probed {r.get('probed')} misses {r.get('misses')}")
        last = wall - seconds
        done += 1


if __name__ == "__main__":
    main()
