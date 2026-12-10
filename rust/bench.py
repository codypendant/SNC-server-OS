#!/usr/bin/env python3
"""Rust shard vs C++ engine, one shard, every op durable, no checkpoints. Runs alternate engines and keep fresh
data directories; prints CSV rows.

  engine    examples/shard_bench vs snc_bench --shards 1 --no-checkpoint (in process; same objects, depth, mix)
  recovery  the same at 3, 10 and 30 s of load, so the WAL to replay grows
  server    net_bench (closed loop) vs snc_rs_server and snc_server --shards 1 (the test binary's limits apply)
  segment   examples/segment_bench: sparse vs fallocate vs zero-filled segment, 4 KiB and 64 KiB commits

Usage: bench.py CXX_BUILD DIR [REPS]   (run from rust/ after cargo build --release --examples)
"""
import os
import re
import shutil
import socket
import subprocess
import sys
import time

CXX, DIR = sys.argv[1], sys.argv[2]
REPS = int(sys.argv[3]) if len(sys.argv) > 3 else 3
RS = os.path.abspath("target/release")
OBJECTS = 100000


def fresh(name):
    d = os.path.join(DIR, name)
    shutil.rmtree(d, ignore_errors=True)
    return d


def num(pat, text):
    return re.search(pat, text).group(1)


def rust(seconds, depth, reads):
    d = fresh("rs")
    out = subprocess.run([f"{RS}/examples/shard_bench", d, str(OBJECTS), str(seconds), str(depth), str(reads)],
                         capture_output=True, text=True, check=True).stdout
    shutil.rmtree(d)
    return (num(r"ops/s (\d+)", out), num(r"p50 (\d+)", out), num(r"p99 (\d+)", out), num(r"segments (\d+)", out),
            num(r"in ([\d.]+)s", out))


def cxx(seconds, depth, reads):
    d = fresh("cx")
    out = subprocess.run([f"{CXX}/snc_bench", "--shards", "1", "--objects", str(OBJECTS), "--seconds", str(seconds),
                          "--depth", str(depth), "--reads", str(reads), "--data-dir", d, "--no-checkpoint"],
                         capture_output=True, text=True, check=True).stdout
    shutil.rmtree(d)
    return (num(r"ops/s (\d+)", out), num(r"p50 (\d+)", out), num(r"p99 (\d+)", out), num(r"(\d+) segments", out),
            num(r"WAL records\) in ([\d.]+)s", out))


def wait_port(port):
    for _ in range(400):
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            return
        except OSError:
            time.sleep(0.025)
    sys.exit("server did not start")


def server(engine, depth, reads):
    d, port = fresh("srv"), 24000
    cmd = ([f"{RS}/snc_rs_server", "--data-dir", d, "--port", str(port)] if engine == "rust" else
           [f"{CXX}/snc_server", "--shards", "1", "--data-dir", d, "--port", str(port)])
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_port(port)
        out = subprocess.run([f"{CXX}/net_bench", "--port", str(port), "--threads", "2", "--depth", str(depth),
                              "--objects", "10000", "--seconds", "10", "--transfer", "0", "--reads", str(reads)],
                             capture_output=True, text=True, check=True).stdout
    finally:
        p.terminate()
        p.wait()
        shutil.rmtree(d)
    return num(r"ops/s (\d+)", out), num(r"p50 (\d+)", out), num(r"p99 (\d+)", out)


print("section,rep,engine,seconds,depth,reads,ops_s,p50_ns,p99_ns,segments,recovery_s")
for rep in range(REPS):
    engines = [("rust", rust), ("cxx", cxx)][:: 1 if rep % 2 == 0 else -1]
    for depth, reads in ((1, 0), (32, 0), (32, 20)):
        for name, f in engines:
            print("engine", rep, name, 10, depth, reads, *f(10, depth, reads), sep=",", flush=True)
    for seconds in (3, 30):
        for name, f in engines:
            print("recovery", rep, name, seconds, 32, 0, *f(seconds, 32, 0), sep=",", flush=True)
    for depth, reads in ((1, 0), (32, 0), (32, 20)):
        for name, _ in engines:
            print("server", rep, name, 10, depth, reads, *server(name, depth, reads), "", "", sep=",", flush=True)
print("section,rep,mode,commit_bytes,create_ms,commits,commits_per_s,p50_us,p99_us,max_us")
for size in (4096, 65536):
    out = subprocess.run([f"{RS}/examples/segment_bench", DIR, str(size), str(REPS)], capture_output=True, text=True,
                         check=True).stdout
    for line in out.splitlines()[1:]:
        mode, rep, *rest = line.split(",")
        print("segment", rep, mode, size, *rest, sep=",", flush=True)
