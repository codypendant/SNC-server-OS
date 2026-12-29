#!/usr/bin/env python3
"""Rust and C++ servers in turn on one data directory, SIGKILL under net_bench load with --checkpoint-s 1.
After every kill, the next engine's start is checked against every round's acknowledgements (snc.py bounds).
Usage: killmix.py WT BUILD RS_SERVER WORK ROUNDS SEED ORDER(alt|rust|cxx)"""
import json, os, random, signal, subprocess, sys, time

wt, build, rs, work, rounds, seed, order = sys.argv[1:8]
sys.path.insert(0, os.path.join(wt, "bench/durability"))
os.environ.setdefault("DLW_MNT", os.path.join(work, "mnt"))
os.makedirs(os.environ["DLW_MNT"], exist_ok=True)
from snc import bounds, judge, read_all, wait_port  # noqa: E402

L = os.environ["SNC_SERVER_ARGS"].split()
data = os.path.join(work, "data")
rng = random.Random(int(seed))
port = 7700 + int(seed) % 50 * 2
done, stats = [], {"rounds": 0, "refused": 0, "bad_rounds": 0, "accounts_checked": 0, "lost_or_wrong": 0,
                   "deleted": 0, "engines": []}


def start(engine):
    log = open(os.path.join(work, "server.log"), "a")
    log.write(f"=== {engine}\n"); log.flush()
    if engine == "rust":
        cmd = [rs, "--shards", "2", "--port", str(port), "--data-dir", data, "--checkpoint-s", "1", *L]
    else:
        cmd = [f"{build}/snc_server", "--shards", "2", "--port", str(port), "--admin-port", str(port + 30),
               "--data-dir", data, "--checkpoint-s", "1", *L]
    env = dict(os.environ)
    if engine == "rust" and os.environ.get("RS_FAULT"):
        env["SNC_FAULT"] = os.environ["RS_FAULT"]
    p = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT, env=env)
    ok = all(wait_port(port + i, p, 60) for i in range(2))
    return p, ok


for r in range(int(rounds) + 1):
    engine = {"rust": "rust", "cxx": "cxx"}.get(order) or (["rust", "cxx"][r % 2] if order == "alt" else ["cxx", "rust"][r % 2] if order == "altc" else rng.choice(["rust", "cxx"]))
    p, ok = start(engine)
    stats["engines"].append(engine)
    if not ok and engine == "rust" and os.environ.get("RS_FAULT"):
        p.kill(); p.wait()
        stats["fault_at_start"] = stats.get("fault_at_start", 0) + 1
        print(json.dumps({"round": r, "engine": engine, "fault_at_start": True}), flush=True)
        continue
    if not ok:
        stats["refused"] += 1
        p.kill(); p.wait()
        print(json.dumps({"round": r, "engine": engine, "refused": True}))
        print(open(os.path.join(work, "server.log")).read()[-1500:])
        break
    # check every earlier round
    bad_total = 0
    for acks, k, k2 in done:
        if not os.path.exists(acks):
            continue
        acc, total, _ = bounds(acks, k, k2, 1000, k2)
        try:
            got = read_all(port, sorted(acc))
        except (OSError, RuntimeError):
            time.sleep(1)
            if p.poll() is None:
                raise
            got = None
            break
        bad = [b for b in judge(acc, total, got, 1000) if b[0] != "sum"]
        stats["accounts_checked"] += len(acc)
        bad_total += len(bad)
        if bad:
            print("BAD", acks, bad[:3])
    if p.poll() is not None:
        p.wait()
        stats["fault_in_check"] = stats.get("fault_in_check", 0) + 1
        print(json.dumps({"round": r, "engine": engine, "fault_in_check": True, "bad": bad_total}), flush=True)
        stats["lost_or_wrong"] += bad_total
        continue
    stats["lost_or_wrong"] += bad_total
    stats["bad_rounds"] += bad_total > 0
    if r == int(rounds):
        p.terminate(); p.wait()
        break
    acks = os.path.join(work, f"acks{r}.log")
    nb = subprocess.Popen([f"{build}/net_bench", "--port", str(port), "--objects", "1000", "--seconds", "30",
                           "--transfer", "0", "--reads", "10", "--ack-log", acks],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(rng.uniform(1.5, 4.5))
    k = time.monotonic_ns()
    died = p.poll() is not None
    p.send_signal(signal.SIGKILL); p.wait()
    if died:
        stats["fault_fired"] = stats.get("fault_fired", 0) + 1
    k2 = time.monotonic_ns()
    nb.wait()
    done.append((acks, k, k2))
    stats["rounds"] += 1
    print(json.dumps({"round": r, "engine": engine, "bad": bad_total}), flush=True)

log = open(os.path.join(work, "server.log")).read()
import re
stats["deleted"] = sum(int(x) for x in re.findall(r"(\d+) WAL segments deleted", log))
stats["engines"] = {e: stats["engines"].count(e) for e in ("rust", "cxx")}
print("STATS", json.dumps(stats))
