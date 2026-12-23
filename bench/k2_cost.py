#!/usr/bin/env python3
"""AFR-D-02 D02-3 gate 3: the K2 watermark's cost (docs/r640/D02_K2_COST.md).

Two builds of one commit pair, interleaved: `main` (no watermark) and `k2`.
Each rep and load point: a fresh snc_server (2 shards, durable WAL) on its own
data directory, then net_bench closed loop, durable deposits only. Two load
points: depth 1 (one write in flight, where an extra sync shows most) and
depth 12. Gates on the medians, per load point: k2 ops/s >= 0.90 x main and
k2 p99 <= 1.10 x main. VERDICT PASS only if every load point passes.

INCOMPLETE (exit 3), never PASS or FAIL, when a run errs, the output dir is
not empty, a k2 data directory has no wal/s000/watermark or a main one has
one, or the two arms' rep counts differ.

Usage: k2_cost.py MAIN_BUILD K2_BUILD OUT_DIR --data-root DIR [--reps 7]
       [--seconds 10] [--server-cpus 2,4] [--server-mask 2,4,10,12] [--bench-cpu 6]
"""
import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tests"))
import ports  # noqa: E402
import witness_state  # noqa: E402

DEPTHS = (1, 12)


def run_one(a, build, depth, log):
    data = tempfile.mkdtemp(dir=a.data_root)
    shards = len(a.server_cpus.split(","))
    (port,) = ports.free_ports(1, span=shards)
    mask = ["taskset", "-c", a.server_mask] if a.server_mask else []
    auth = witness_state.Authority(build, data)
    with open(log + ".server.log", "w") as slog:
        srv = subprocess.Popen([*mask, f"{build}/snc_server", "--shards", str(shards), "--cpus", a.server_cpus,
                                "--objects", "200000", "--data-dir", f"{data}/d", "--port", str(port), *auth.args],
                               stdout=slog, stderr=subprocess.STDOUT)
    try:
        if not ports.serving(srv, [port + i for i in range(shards)]):
            raise RuntimeError("snc_server did not start")
        out = subprocess.run([f"{build}/net_bench", "--port", str(port), "--threads", "1", "--cpus", a.bench_cpu,
                              "--objects", "100000", "--seconds", str(a.seconds), "--depth", str(depth),
                              "--reads", "0"], capture_output=True, text=True, timeout=a.seconds * 4 + 120)
        with open(log + ".bench.log", "w") as f:
            f.write(out.stdout + out.stderr)
        if out.returncode != 0:
            raise RuntimeError(f"net_bench exit {out.returncode}")
        wm = os.path.exists(f"{data}/d/wal/s000/watermark")
        return {"ops_s": float(out.stdout.split("ops/s ")[1].split()[0]),
                "p99_ns": float(out.stdout.split(" p99 ")[1].split()[0]), "watermark": wm}
    finally:
        srv.kill()
        srv.wait()
        auth.stop()
        shutil.rmtree(data, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("main_build")
    ap.add_argument("k2_build")
    ap.add_argument("out")
    ap.add_argument("--data-root", required=True)
    ap.add_argument("--reps", type=int, default=7)
    ap.add_argument("--seconds", type=float, default=10)
    ap.add_argument("--server-cpus", default="2,4")
    ap.add_argument("--server-mask", default="")
    ap.add_argument("--bench-cpu", default="6")
    a = ap.parse_args()
    if os.path.exists(a.out) and os.listdir(a.out):
        print(f"INCOMPLETE: {a.out} is not empty")
        return 3
    os.makedirs(f"{a.out}/logs", exist_ok=True)
    arms = [("main", a.main_build), ("k2", a.k2_build)]
    runs, bad = [], []
    for rep in range(a.reps):
        for depth in DEPTHS:
            order = arms if rep % 2 == 0 else arms[::-1]
            for name, build in order:
                try:
                    r = run_one(a, build, depth, f"{a.out}/logs/rep{rep}-d{depth}-{name}")
                except Exception as e:  # noqa: BLE001 - any failure makes the run INCOMPLETE
                    bad.append(f"rep {rep} depth {depth} {name}: {e}")
                    continue
                if r["watermark"] != (name == "k2"):
                    bad.append(f"rep {rep} depth {depth} {name}: watermark file present={r['watermark']}")
                r.update(rep=rep, depth=depth, arm=name)
                runs.append(r)
                print(json.dumps({"rep": r}), flush=True)
    summary, verdict = {}, "PASS"
    for depth in DEPTHS:
        med = {}
        for name, _ in arms:
            xs = [r for r in runs if r["depth"] == depth and r["arm"] == name]
            if len(xs) != a.reps:
                bad.append(f"depth {depth} {name}: {len(xs)} of {a.reps} reps")
                continue
            med[name] = {"ops_s": statistics.median(x["ops_s"] for x in xs),
                         "p99_ns": statistics.median(x["p99_ns"] for x in xs),
                         "ops_min": min(x["ops_s"] for x in xs), "ops_max": max(x["ops_s"] for x in xs)}
        if len(med) == 2:
            t = med["k2"]["ops_s"] / med["main"]["ops_s"]
            p = med["k2"]["p99_ns"] / med["main"]["p99_ns"]
            ok = t >= 0.90 and p <= 1.10
            verdict = verdict if ok else "FAIL"
            summary[f"depth{depth}"] = {**med, "throughput_ratio": t, "p99_ratio": p, "pass": ok}
    if bad:
        verdict = "INCOMPLETE"
    with open(f"{a.out}/k2_cost.json", "w") as f:
        json.dump({"args": vars(a), "runs": runs, "summary": summary, "verdict": verdict, "incomplete": bad}, f,
                  indent=1)
    print("VERDICT", json.dumps({"verdict": verdict, **{k: {"throughput_ratio": round(v["throughput_ratio"], 4),
                                                         "p99_ratio": round(v["p99_ratio"], 4)}
                                                     for k, v in summary.items()}}))
    if bad:
        print("INCOMPLETE:")
        for b in bad:
            print(" ", b)
        return 3
    return 0


if __name__ == "__main__":
    sys.exit(main())
