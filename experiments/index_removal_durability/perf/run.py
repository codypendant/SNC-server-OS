#!/usr/bin/env python3
"""Runs PREREG.md: run.py A_BUILD B_BUILD OUT_DIR. Writes one log per run and summary.json."""
import json
import os
import re
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import tempfile
import time

A, B, OUT = sys.argv[1:4]
BUILDS = {"A": A, "B": B}
MIX = "read=70,deposit=15,transfer=10,index=5"
OBJ = "200000"


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def wait_port(port, t=30):
    end = time.time() + t
    while time.time() < end:
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            return True
        except OSError:
            time.sleep(0.05)
    return False


def one(arm, mode, rate, tag):
    build = BUILDS[arm]
    work = tempfile.mkdtemp(prefix="snc-r36perf-")
    port = free_port()
    while True:
        try:
            socket.create_connection(("127.0.0.1", port + 1), 0.1).close()
            port = free_port()
        except OSError:
            break
    srv = subprocess.Popen([f"{build}/snc_server", "--port", str(port), "--shards", "2", "--cpus", "0,1", "--objects",
                            OBJ, "--data-dir", f"{work}/d"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        assert wait_port(port) and wait_port(port + 1), "server did not start"
        cmd = [f"{build}/net_bench", "--port", str(port), "--threads", "2", "--cpus", "2,3", "--objects", OBJ, "--mix", MIX]
        cmd += ["--depth", "16", "--seconds", "20"] if mode == "closed" else ["--rate", str(rate), "--warmup", "3",
                                                                           "--seconds", "20"]
        cl = subprocess.run(cmd, capture_output=True, text=True, timeout=600)
    finally:
        srv.send_signal(signal.SIGTERM)
        sout, _ = srv.communicate(timeout=120)
        shutil.rmtree(work, ignore_errors=True)
    text = f"$ {' '.join(cmd)}\nexit {cl.returncode}\n{cl.stdout}{cl.stderr}\n--- server exit {srv.returncode}\n{sout}"
    with open(f"{OUT}/{tag}.log", "w") as f:
        f.write(text)
    return parse(text, cl.returncode, srv.returncode)


def parse(text, crc, src):
    r = {"client_exit": crc, "server_exit": src}
    m = re.search(r"total ops/s (\d+)", text)
    r["ops"] = int(m.group(1)) if m else None
    m = re.search(r"ops/s \d+\s+errors (\d+)", text)
    r["errors"] = int(m.group(1)) if m else None
    m = re.search(r"index ops/s \d+\s+ok (\d+)\s+empty (\d+)\s+refused (\d+)\s+errors (\d+)", text)
    if m:
        r["index_ok"], r["index_empty"], r["index_refused"], r["index_errors"] = map(int, m.groups())
    for kind in ("total", "index", "deposit"):
        m = re.search(rf"  {kind} latency ns  n \d+  p50 (\d+)  p95 \d+  p99 (\d+)", text)
        if m:
            r[f"{kind}_p50"], r[f"{kind}_p99"] = int(m.group(1)), int(m.group(2))
    parts = [tuple(map(int, x)) for x in re.findall(r"index parts (\d+) held (\d+)", text)]
    if parts:
        r["index_parts"], r["index_held"] = sum(p[0] for p in parts), sum(p[1] for p in parts)
    r["void"] = crc != 0 or src != 0 or not r.get("errors") == 0 or r["ops"] is None
    return r


def slot(arm, mode, rate, tag):
    r = one(arm, mode, rate, tag)
    if r["void"]:
        r = one(arm, mode, rate, tag + "-rerun")
        r["rerun"] = True
    return r


def main():
    os.makedirs(OUT, exist_ok=True)
    runs = []
    for rnd in range(1, 6):
        order = ["A", "B"] if rnd % 2 else ["B", "A"]
        for arm in order:
            runs.append({"round": rnd, "arm": arm, "mode": "closed", **slot(arm, "closed", 0, f"r{rnd}-{arm}-closed")})
            print(json.dumps(runs[-1]), flush=True)
    rate = int(statistics.median(r["ops"] for r in runs if r["arm"] == "A") * 0.5) // 1000 * 1000
    for rnd in range(1, 6):
        order = ["A", "B"] if rnd % 2 else ["B", "A"]
        for arm in order:
            runs.append({"round": rnd, "arm": arm, "mode": "open", "rate": rate,
                         **slot(arm, "open", rate, f"r{rnd}-{arm}-open")})
            print(json.dumps(runs[-1]), flush=True)
    with open(f"{OUT}/runs.json", "w") as f:
        json.dump(runs, f, indent=1)

    def med(arm, mode, key):
        v = [r[key] for r in runs if r["arm"] == arm and r["mode"] == mode and not r["void"] and key in r]
        return (statistics.median(v), min(v), max(v)) if v else (None, None, None)

    s = {"rate": rate}
    for key, mode in (("ops", "closed"), ("total_p99", "open"), ("index_p99", "open"), ("deposit_p99", "open")):
        s[f"{mode}_{key}"] = {"A": med("A", mode, key), "B": med("B", mode, key)}
    s["index_empty"] = {a: sum(r.get("index_empty", 0) for r in runs if r["arm"] == a) for a in "AB"}
    held = [r["index_held"] / r["index_parts"] for r in runs if r["arm"] == "B" and r.get("index_parts")]
    s["B_share_held"] = (statistics.median(held), min(held), max(held)) if held else None
    a_ops, b_ops = s["closed_ops"]["A"][0], s["closed_ops"]["B"][0]
    a_tot, b_tot = s["open_total_p99"]["A"][0], s["open_total_p99"]["B"][0]
    a_idx, b_idx, a_dep = s["open_index_p99"]["A"][0], s["open_index_p99"]["B"][0], s["open_deposit_p99"]["A"][0]
    void = any(r["void"] for r in runs)
    s["rules"] = {
        "1_throughput": b_ops >= 0.95 * a_ops,
        "2_total_p99": b_tot <= 1.10 * a_tot,
        "3_index_p99": b_idx <= 1.10 * max(a_idx, a_dep),
        "4_B_empty_zero": s["index_empty"]["B"] == 0,
    }
    s["result"] = "INCOMPLETE" if void else ("PASS" if all(s["rules"].values()) else "FAIL")
    with open(f"{OUT}/summary.json", "w") as f:
        json.dump(s, f, indent=1)
    print(json.dumps(s, indent=1))


if __name__ == "__main__":
    main()
