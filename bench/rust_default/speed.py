#!/usr/bin/env python3
"""Gate 5 of docs/RUST_DEFAULT_PLAN.md: how fast Rust is beside C++, cell by cell, by the limits of a criteria file that
was frozen with its checksum before the first run that counts.

  speed.py run CRITERIA CXX RUST OUT [--data DIR] [--sha SHA256] [--only TEXT]
  speed.py judge CRITERIA OUT

CXX is a C++ build directory, RUST one with snc_rs_server, snc_rs_witness and snc_rs_ctl. OUT/runs.jsonl gets a line for
every run; started again, it goes on where it stopped. --sha: refuse another criteria file than that one.

Cells. In each the engines take turns, five runs each, always on new directories:
  speed    requests answered per second, each client sending its next when one is answered: a single node and a pair
           with witnesses, without TLS and with it; one shard and all; three mixes; few and many requests under way
  p99      the time of 99 % of the answers at 70 % of the slower engine's speed, requests due at fixed times whether or
           not the last is answered, checkpoints on
  restart  from the start of a killed server to the first read answered by every shard: per million log records, and
           from a checkpoint
  memory   what the server holds with a million accounts
  move     how long a client is refused while a slot moves (bench/s1_move.py)
  tmpfs    `speed` with many requests where a sync costs nothing. It says how much of a result is the disk, and has no
           limit

The engines' own witnesses and snc_ctl run with them; the load is the same net_bench for both."""
import argparse
import hashlib
import json
import os
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.join(HERE, "..", "..")
sys.path.insert(0, os.path.join(REPO, "tests", "switch"))
ENGINES = ("cxx", "rust")


def cells(c):
    """Every cell, in the order of the runs."""
    out = [{"kind": "speed", "setup": s, "size": z, "mix": m, "under_way": u}
           for s in c["setups"] for z in ("one", "all") for m in c["mixes"] for u in ("few", "many")]
    out += [{"kind": "p99", "setup": s, "size": z, "mix": m} for s in c["setups"] for z in ("one", "all") for m in c["mixes"]]
    out += [{"kind": "restart", "size": z, "from": f} for z in ("one", "all") for f in ("log", "checkpoint")]
    out += [{"kind": "memory", "size": "all"}, {"kind": "move"}]
    out += [{"kind": "tmpfs", "setup": s, "size": z, "mix": m, "under_way": "many"}
            for s in c["setups"] for z in ("one", "all") for m in c["mixes"]]
    return out


def name(cell):
    return " ".join(cell.values())


# ---- the verdict ----

def verdict(c, cell, runs):
    """What the runs of one cell say. `runs`: attempt 0 and, if that was noisy, attempt 1, which then counts."""
    kind, need = cell["kind"], c["reps_tmpfs"] if cell["kind"] == "tmpfs" else c["reps"]
    last = max((r["attempt"] for r in runs), default=0)
    got = {e: [r for r in runs if r["attempt"] == last and r["engine"] == e] for e in ENGINES}
    why = [f"{e} {r['rep']}: {r['void']}" for e in ENGINES for r in got[e] if r.get("void")]
    why += [f"{len(got[e])} of {need} runs of {e}" for e in ENGINES if len(got[e]) != need]
    if why:
        return {"verdict": "not decided", "why": why, "again": False}
    v = {e: [r["value"] for r in got[e]] for e in ENGINES}
    med = {e: statistics.median(v[e]) for e in ENGINES}
    out = {"median": med, "ratio": round(med["rust"] / med["cxx"], 4), "range": {e: [min(v[e]), max(v[e])] for e in ENGINES},
           "cv": {e: round(statistics.pstdev(v[e]) / statistics.mean(v[e]), 4) for e in ENGINES}, "again": False}
    apart = max(v["rust"]) < min(v["cxx"]) or max(v["cxx"]) < min(v["rust"])
    out["differ"] = apart and not 0.95 <= out["ratio"] <= 1.05
    out["explain"] = not 0.67 <= out["ratio"] <= 1.5
    if kind == "tmpfs":
        return {**out, "verdict": "for information"}
    if noisy := [e for e in ENGINES if out["cv"][e] > c["cv"][kind]]:
        return {**out, "verdict": "not decided", "why": [f"noisy: {', '.join(noisy)}"], "again": last == 0}
    limit = c["limits"][kind]
    good = out["ratio"] >= limit["least"] if "least" in limit else out["ratio"] <= limit["most"]
    return {**out, "verdict": "passed" if good else "failed"}


def judge(c, runs):
    table = {name(x): verdict(c, x, [r for r in runs if r["cell"] == name(x)]) for x in cells(c)}
    said = [v["verdict"] for v in table.values()]
    return table, "failed" if "failed" in said else "not decided" if "not decided" in said else "passed"


# ---- one run ----

class Machine:
    """One cluster of one group, on the CPUs that the criteria name."""

    def __init__(self, c, data, engine, setup, size, objects, checkpoint_s):
        import cluster
        self.c, self.z = c, c["sizes"][f"{'single' if setup == 'single' else 'pair'} {size}"]
        self.work = tempfile.mkdtemp(prefix="snc-speed-", dir=data)
        self.cl = None
        try:
            self.cl = cluster.Cluster(self.work, {engine: BIN[engine]}, groups=1, pair=setup != "single", engine=engine,
                                      shards=self.z["shards"], objects=objects, checkpoint_s=checkpoint_s,
                                      tls=setup == "pair-tls", place=self.place)
        except BaseException:
            self.close()
            raise

    def place(self, process):
        where = self.z.get({"n1": "primary", "n2": "standby"}.get(process, "witnesses"))
        if not where:
            return [], []
        return ["taskset", "-c", where["all"]], ["--cpus", where["shards"]] if "shards" in where else []

    def bench(self, mix, depth, *more, objects=None):
        b = self.z["bench"]
        on = ["taskset", "-c", b["cpus"]] if b.get("cpus") else []
        args = [*on, f"{CXX}/net_bench", "--port", self.cl.ports[1]["client"], "--threads", b["threads"],
                *(["--cpus", b["cpus"]] if b.get("cpus") else []), "--objects", objects or self.c["objects"], "--depth", depth,
                "--mix", self.c["mixes"][mix], *more]
        if self.cl.with_tls:
            args += ["--tls-dir", f"{self.work}/ca/app", "--cluster-name", "lab"]
        r = subprocess.run([str(a) for a in args], capture_output=True, text=True, timeout=600)
        if r.returncode:
            raise RuntimeError(f"net_bench exit {r.returncode}: {(r.stdout + r.stderr)[-600:]}")
        return r.stdout

    def gauges(self):
        out = {}
        for s in range(self.z["shards"]):
            said = self.cl.ask(self.cl.ports[1]["admin"], f"GAUGES {s}")
            out.update(x.split("=", 1) for x in said.split() if "=" in x)
        return out

    def each(self, gauge):
        g = self.gauges()
        return [int(g[f"s{s}.{gauge}"]) for s in range(self.z["shards"])]

    def sound(self):
        """Why what was measured does not count."""
        why = []
        if not self.cl.serves(1) or self.cl.pair and self.cl.fields(1, "STATUS").get("achievable") != "ha":
            why.append("the node no longer serves with its copies")
        for who, k in (("primary", "n1"), ("standby", "n2")):
            if k in self.cl.procs and who in self.z:
                free, pinned = cpus(self.z[who]["all"]), cpus(self.z[who]["shards"])
                at = [cpus(a) for a in allowed(self.cl.procs[k].pid)]
                if sorted(min(a) for a in at if len(a) == 1) != sorted(pinned) or any(not a <= free for a in at):
                    why.append(f"a thread of the {who} is not where it belongs: {at}")
        return why

    def close(self):
        if self.cl:
            self.cl.close()
        shutil.rmtree(self.work)


def cpus(text):
    out = set()
    for part in text.split(","):
        lo, _, hi = part.partition("-")
        out.update(range(int(lo), int(hi or lo) + 1))
    return out


def allowed(pid):
    out = []
    for t in os.listdir(f"/proc/{pid}/task"):
        try:
            text = open(f"/proc/{pid}/task/{t}/status").read()
        except FileNotFoundError:
            continue
        if not text.startswith("Name:\tiou-"):
            out.append(text.split("Cpus_allowed_list:")[1].split()[0])
    return out


def num(pattern, text):
    return float(re.search(pattern, text).group(1))


def load_run(c, data, engine, cell, rate):
    m = Machine(c, data, engine, cell["setup"], cell["size"], 2 * c["objects"], c["checkpoint_s"] if rate else 0)
    try:
        depth = m.z["under_way"][cell.get("under_way", "many")]
        more = ["--seconds", c["seconds"]] + (["--rate", int(rate), "--warmup", c["warmup"]] if rate else [])
        ids = ["--ids", f"{m.work}/ids"]
        m.bench(cell["mix"], m.z["under_way"]["many"], "--seconds", 0.1, *ids)  # makes the accounts, quickly
        out = m.bench(cell["mix"], depth, *more, *ids)
        total = re.search(r"total latency ns  n (\d+) .* p99 (\d+) ", out)
        why = m.sound()
        r = {"direct": min(m.each("wal_direct")), "samples": int(total[1]), "p99_ns": int(total[2]),
             "ops_s": num(r"total ops/s (\d+)", out)}
        refused = [int(x) for x in re.search(r"errors (\d+)  overloaded (\d+)  stale (\d+)\n  rejected (\d+)", out).groups()]
        if any(refused):
            why.append(f"errors, overloaded, stale, rejected: {refused}")
        if rate and "drained yes" not in out:
            why.append("requests were left unanswered")
        if r["samples"] < c["samples"]:
            why.append(f"{r['samples']} answers, {c['samples']} needed")
        return {**r, "value": r["p99_ns"] if rate else r["ops_s"]}, why
    finally:
        m.close()


def restart(c, data, engine, cell):
    import load
    log = cell["from"] == "log"
    objects = c["objects"] if log else c["million"]
    m = Machine(c, data, engine, "single", cell["size"], 2 * objects, 0 if log else 1)
    try:
        cl, net = m.cl, m.cl.net_of("app")
        args = load.struct.pack("<qQBB6s64s96s", 1, 1, 1, 1, b"", b"e", b"n")
        ids = [load.Port(net, cl.ports[1]["client"] + s).call(load.CREATE, load.ACCOUNT, load.NOBODY, args)
               for s in range(m.z["shards"])]
        assert all(i[0] == "OK" for i in ids), ids
        m.bench("deposit", m.z["under_way"]["many"], "--seconds", c["restart_s"] if log else 1, objects=objects)
        if not log:
            done = m.each("ckpt_completed")
            # The one under way may have begun before the last deposit: two more.
            end = time.time() + 120
            while min(b - a for a, b in zip(done, m.each("ckpt_completed"))) < 2:
                assert time.time() < end, "no checkpoint"
                time.sleep(0.1)
        records = sum(m.each("wal_next_lsn"))
        why = m.sound()
        cl.stop("n1")
        began = time.monotonic()
        cl.spawn(1, engine)
        for s, i in enumerate(ids):
            while True:
                assert time.monotonic() - began < 300 and cl.procs["n1"].poll() is None, "it does not start again"
                try:
                    if load.Port(net, cl.ports[1]["client"] + s).call(load.EXEC, load.BALANCE, i[3])[0] == "OK":
                        break
                except (load.Lost, OSError):
                    pass
                time.sleep(0.002)
        took = time.monotonic() - began
        return {"seconds": took, "records": records, "value": took / records * 1e6 if log else took}, why
    finally:
        m.close()


def memory(c, data, engine, cell):
    m = Machine(c, data, engine, "single", cell["size"], c["million"], 0)
    try:
        m.bench("deposit", m.z["under_way"]["many"], "--seconds", 1, objects=c["million"])
        time.sleep(2)
        status = open(f"/proc/{m.cl.procs['n1'].pid}/status").read()
        return {"value": num(r"VmRSS:\s+(\d+)", status), "peak": num(r"VmHWM:\s+(\d+)", status)}, m.sound()
    finally:
        m.close()


def move(c, data, engine, cell):
    with tempfile.TemporaryDirectory(prefix="snc-speed-", dir=data) as d:
        for x in ("server", "witness", "ctl"):
            os.symlink(BIN[engine][x], f"{d}/snc_{x}")
        os.symlink(f"{CXX}/snc_load", f"{d}/snc_load")
        r = subprocess.run([sys.executable, f"{REPO}/bench/s1_move.py", d, "--objects", str(c["move_objects"])],
                           capture_output=True, text=True, timeout=900, env={**os.environ, "TMPDIR": d})
        if r.returncode:
            raise RuntimeError(r.stderr[-800:])
        said = json.loads(r.stdout)
    why = [] if said["move"].strip().endswith("DONE") else [f"the move ended with {said['move']}"]
    if "e_migrating_client_ms" not in said:
        return {"value": None}, [*why, "no client was refused"]
    return {"value": said["e_migrating_client_ms"], "trace_ms": said.get("e_migrating_trace_ms"), "move_s": said["move_s"]}, why


def one(c, data, engine, cell, rate):
    kind = cell["kind"]
    if kind == "tmpfs":
        data = "/dev/shm"
    run = {"restart": restart, "memory": memory, "move": move}.get(kind)
    try:
        r, why = run(c, data, engine, cell) if run else load_run(c, data, engine, cell, rate)
        if kind in ("speed", "p99") and r["direct"] != 1:
            why.append("the log is not written directly")
    except Exception as e:  # noqa: BLE001
        r, why = {}, [repr(e)]
    return {**r, **({"void": "; ".join(why)} if why else {})}


# ---- all of them ----

def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def read(out):
    path = f"{out}/runs.jsonl"
    return [json.loads(x) for x in open(path)] if os.path.exists(path) else []


def rate_of(c, cell, runs):
    """70 % of the slower engine's speed in the cell with many requests."""
    of = name({**cell, "kind": "speed", "under_way": "many"})
    v = verdict(c, {"kind": "speed"}, [r for r in runs if r["cell"] == of])
    return 0.7 * min(v["median"].values()) if "median" in v else None


def run_all(a, c):
    os.makedirs(a.out, exist_ok=True)
    us = {"criteria": sha(a.criteria), "net_bench": sha(f"{CXX}/net_bench"),
          **{f"{e} {x}": sha(BIN[e][x]) for e in ENGINES for x in BIN[e]}}
    about = f"{a.out}/programs.json"
    if os.path.exists(about):
        assert json.load(open(about)) == us, f"{a.out} holds runs of other programs or criteria"
    else:
        with open(about, "w") as f:
            json.dump(us, f, indent=1)
        with open(f"{a.out}/machine.txt", "w") as f:
            subprocess.run([f"{REPO}/bench/manifest.sh", "gate5", a.data], stdout=f, check=True)
    runs = read(a.out)
    with open(f"{a.out}/runs.jsonl", "a", buffering=1) as f:
        for cell in cells(c):
            if a.only and a.only not in name(cell):
                continue
            n = name(cell)
            rate = None
            if cell["kind"] == "p99":
                rate = rate_of(c, cell, runs)
                if not rate:
                    print(f"{n}: not run, its speed is not known", flush=True)
                    continue
            for attempt in (0, 1):
                mine = [r for r in runs if r["cell"] == n]
                if attempt and not verdict(c, cell, mine)["again"]:
                    break
                for rep in range(c["reps_tmpfs"] if cell["kind"] == "tmpfs" else c["reps"]):
                    for e in ENGINES[:: 1 if rep % 2 == 0 else -1]:
                        if any((r["attempt"], r["rep"], r["engine"]) == (attempt, rep, e) for r in mine):
                            continue
                        r = {"cell": n, "attempt": attempt, "rep": rep, "engine": e, **({"rate": rate} if rate else {}),
                             "at": time.strftime("%FT%TZ", time.gmtime()), **one(c, a.data, e, cell, rate)}
                        runs.append(r)
                        f.write(json.dumps(r) + "\n")
                        print(json.dumps(r), flush=True)


def report(c, runs, out):
    table, said = judge(c, runs)
    for n, v in table.items():
        ratio = f"{v['ratio']:.3f}" if "ratio" in v else "-"
        notes = [*v.get("why", []), *(["explain"] if v.get("explain") else []), *(["a difference"] if v.get("differ") else [])]
        print(f"{n:42} {ratio:>7}  {v['verdict']:16} {'; '.join(notes)[:300]}")
    print("GATE 5:", said)
    with open(f"{out}/verdict.json", "w") as f:
        json.dump({"gate": said, "cells": table}, f, indent=1)


def main():
    global CXX, BIN
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="do", required=True)
    for do in ("run", "judge"):
        p = sub.add_parser(do)
        p.add_argument("criteria")
        for x in ("cxx", "rust") if do == "run" else ():
            p.add_argument(x, type=os.path.abspath)
        p.add_argument("out")
        if do == "run":
            p.add_argument("--data", default="/var/tmp")
            p.add_argument("--sha")
            p.add_argument("--only")
    a = ap.parse_args()
    c = json.load(open(a.criteria))
    if a.do == "run":
        assert a.sha in (None, sha(a.criteria)), f"{a.criteria} is not the one that was frozen"
        CXX = a.cxx
        BIN = {"cxx": {x: f"{a.cxx}/snc_{x}" for x in ("server", "witness", "ctl")},
               "rust": {x: f"{a.rust}/snc_rs_{x}" for x in ("server", "witness", "ctl")}}
        signal.signal(signal.SIGTERM, signal.default_int_handler)  # a stop ends the run's processes too
        run_all(a, c)
    report(c, read(a.out), a.out)


if __name__ == "__main__":
    main()
