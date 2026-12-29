#!/usr/bin/env python3
"""Duet 837b (writer engine chosen by last arg: rust|cxx). Duet 837 probe k1: snc_rs_server with a checkpoint every CKPT seconds under net_bench deposits (ack log), SIGKILLed at
a random moment. Then a copy each is started by Rust and by C++ (snc_server): refused?, acknowledged accounts lost or
out of bounds (bench/durability/snc.py's mark check, mark = kill time), and whether both engines read the same balances.
Optionally a C++ run follows on the Rust-recovered directory and Rust again (alternation).
Usage: k1_kill_ckpt.py WT BUILD RSBIN RUNS SEED SHARDS CKPT"""
import json, os, random, shutil, signal, subprocess, sys, tempfile, time, collections

WT, BUILD, RS, RUNS, SEED, SHARDS, CKPT = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5]), sys.argv[6], sys.argv[7]
WRITER = RS if sys.argv[8] == "rust" else f"{BUILD}/snc_server"
sys.path.insert(0, f"{WT}/tests")
sys.path.insert(0, f"{WT}/bench/durability")
import witness_state  # noqa
from ports import free_ports, serving  # noqa
from snc import bounds, judge, read_all  # noqa

rng = random.Random(SEED)
stats = collections.Counter()
bad = []


def start(binary, d, auth, log, extra=()):
    port = free_ports(1, span=16)[0]
    proc = subprocess.Popen([binary, "--shards", SHARDS, "--port", str(port), "--admin-port", str(port + 15), "--data-dir", d,
                             *extra, *auth.args], stdout=log, stderr=subprocess.STDOUT)
    if serving(proc, [port, port + 15]):
        return proc, port
    proc.kill()
    proc.wait()
    return None, port


def stop(p):
    p.terminate()
    try:
        p.wait(30)
    except subprocess.TimeoutExpired:
        p.kill(); p.wait()


def check(binary, d, auth, log, acc, total):
    proc, port = start(binary, d, auth, log)
    if proc is None:
        return None
    try:
        got = None
        for _ in range(20):
            got = read_all(port, sorted(acc))
            if not judge(acc, total, got, 1000):
                break
            time.sleep(0.1)
        return got
    finally:
        stop(proc)


os.makedirs("/tmp/duet837b/work", exist_ok=True)
for run in range(RUNS):
    work = tempfile.mkdtemp(prefix="k1-", dir="/tmp/duet837b/work")
    auth = witness_state.Authority(BUILD, work)
    log = open(f"{work}/server.log", "a")
    d = f"{work}/d"
    try:
        proc, port = start(WRITER, d, auth, log, ["--checkpoint-s", CKPT, "--group-commit-us", str(rng.choice([50, 2000, 20000]))])
        if proc is None:
            stats["first start failed"] += 1
            continue
        acks = f"{work}/acks"
        nb = subprocess.Popen([f"{BUILD}/net_bench", "--port", str(port), "--threads", "2", "--objects", "3000", "--seconds", "8",
                               "--transfer", "0", "--depth", "64", "--reads", "20", "--ack-log", acks],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(0.5 + rng.random() * 4)
        proc.send_signal(signal.SIGKILL)
        kill_ns = time.time_ns()
        proc.wait()
        nb.wait()
        if not os.path.exists(acks):
            stats["no ack log"] += 1
            continue
        acc, total, _ = bounds(acks, kill_ns, kill_ns, 1000, kill_ns)
        stats["acknowledged accounts (must exist)"] += sum(v[0] for v in acc.values())
        ck = [f for f in os.listdir(f"{d}/ckpt")] if os.path.isdir(f"{d}/ckpt") else []
        stats[f"ckpt dirs left: {len(ck)}"] += 1
        res = {}
        for name, binary in (("rust", RS), ("cxx", f"{BUILD}/snc_server")):
            c = f"{work}/{name}"
            shutil.copytree(d, c, symlinks=True)
            got = check(binary, c, auth, log, acc, total)
            if got is None:
                stats[f"{name}: REFUSED"] += 1
                bad.append((run, name, "refused", open(f"{work}/server.log").read()[-300:]))
                continue
            b = judge(acc, total, got, 1000)
            stats[f"{name}: started"] += 1
            stats[f"{name}: bad accounts"] += len(b)
            if b:
                bad.append((run, name, "bad", b[:3]))
            res[name] = got
            if name == "rust":  # alternate: C++ on what Rust recovered, then Rust again
                got2 = check(f"{BUILD}/snc_server", c, auth, log, acc, total)
                got3 = got2 is not None and check(binary, c, auth, log, acc, total)
                stats["alternation rust->cxx->rust same"] += bool(got2 == got and got3 == got)
                if not (got2 == got and got3 == got):
                    bad.append((run, "alternation differs", got2 is None, got3 is None or got3 is False))
        if len(res) == 2:
            stats["engines agree"] += res["rust"] == res["cxx"]
            if res["rust"] != res["cxx"]:
                bad.append((run, "engines differ", sum(res["rust"][k] != res["cxx"][k] for k in res["rust"])))
        shutil.rmtree(work) if not bad or bad[-1][0] != run else None
    finally:
        log.close()
        auth.stop()
for k, v in sorted(stats.items()):
    print(f"{k}: {v}")
print("unexpected:", len(bad))
for b in bad[:15]:
    print("  ", b)
