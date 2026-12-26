#!/usr/bin/env python3
"""Reads on the standby (docs/REPLICATION.md).

Primary snc_server on cores 0-1, sync replication to a standby whose two
shards share core 2, with --standby-reads 200 (200 ms read leases). 1M
accounts, created once through the primary. Two net_bench clients share
core 3 for 8 s, each with one thread and 512 requests in flight:

  on-primary:  a writer (deposits) and a reader (get_balance), both on the
               primary.
  split:       the same writer on the primary, the reader on the standby.

Reports each client's ops/s and the reader's stale answers (E_STALE).
Prints CSV rows; usage: run_standby_reads.py [--reps N] [--out FILE].
"""
import argparse
import csv
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import time

BUILD = "build"
WORK = "/tmp/snc-standby-reads-bench"


def wait_port(port, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            return
        except OSError:
            time.sleep(0.05)
    sys.exit(f"port {port} never opened")


def space_of(path, timeout=60):
    """The space UUID a started snc_server prints ("space uuid HEX")."""
    t_end = time.time() + timeout
    while time.time() < t_end:
        m = re.search(r"^space uuid (\w+)", open(path).read(), re.M)
        if m:
            return m[1]
        time.sleep(0.05)
    raise RuntimeError(f"no space uuid line in {path}")


def bench_args(port, reads, seconds, ids):
    return [f"{BUILD}/net_bench", "--port", str(port), "--threads", "1", "--cpus", "3",
            "--objects", "1000000", "--seconds", str(seconds), "--route", "owner", "--reads",
            str(reads), "--depth", "512", "--ids", ids]


def parse(out):
    m = re.search(r"ops/s (\d+)\s+errors (\d+)\s+overloaded (\d+)\s+stale (\d+)", out)
    if not m:
        sys.exit("net_bench failed:\n" + out)
    return int(m[1]), int(m[4]), int(m[2])


def run(case, port, seconds):
    shutil.rmtree(WORK, ignore_errors=True)
    os.makedirs(WORK)
    p_cli, s_cli, repl, lport = port, port + 10, port + 20, port + 30
    lw = subprocess.Popen([f"{BUILD}/snc_witness", "--port", str(lport), "--state", f"{WORK}/lease",
                           "--id", "0", "--peers", f"127.0.0.1:{lport}", "--new-state", "1"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wait_port(lport)
    la = ["--lease-authority", subprocess.run([f"{BUILD}/snc_ctl", "--control", f"127.0.0.1:{lport}", "lease-authority"],
                                              capture_output=True, text=True, check=True).stdout.strip()]
    ids = f"{WORK}/ids"
    # The primary founds the space; the standby joins with its UUID (N1).
    with open(f"{WORK}/p.out", "w") as out:
        prim = subprocess.Popen(
            [f"{BUILD}/snc_server", "--cpus", "0,1", "--port", str(p_cli), "--data-dir", f"{WORK}/p",
             "--replica-of", f"127.0.0.1:{repl}", "--accept-acked-write-loss", "--leases", f"127.0.0.1:{lport}"] + la,
            stdout=out, stderr=subprocess.DEVNULL)
    wait_port(p_cli)
    uuid = space_of(f"{WORK}/p.out")
    sb = subprocess.Popen(
        [f"{BUILD}/snc_server", "--cpus", "2,2", "--port", str(s_cli), "--standby", str(repl),
         "--data-dir", f"{WORK}/s", "--space-uuid", uuid, "--standby-reads", "200",
         "--leases", f"127.0.0.1:{lport}"] + la,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wait_port(s_cli)
    # Create the accounts (and the ID list) through the primary.
    subprocess.run(bench_args(p_cli, 100, 0.1, ids), capture_output=True, check=True, timeout=300)
    writer = subprocess.Popen(bench_args(p_cli, 0, seconds, ids), stdout=subprocess.PIPE, text=True)
    reader = subprocess.Popen(bench_args(s_cli if case == "split" else p_cli, 100, seconds, ids),
                              stdout=subprocess.PIPE, text=True)
    w_out, r_out = writer.communicate(timeout=300)[0], reader.communicate(timeout=300)[0]
    w_ops, _, _ = parse(w_out)
    r_ops, r_stale, r_err = parse(r_out)
    for p in (prim, sb, lw):
        p.send_signal(signal.SIGTERM)
    for p in (prim, sb, lw):
        p.wait(timeout=120)
    return dict(case=case, writer_ops_s=w_ops, reader_ops_s=r_ops, total_ops_s=w_ops + r_ops,
                reader_stale=r_stale, reader_errors=r_err)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--reps", type=int, default=3)
    ap.add_argument("--seconds", type=int, default=8)
    ap.add_argument("--out", default="bench/results/standby_reads.csv")
    a = ap.parse_args()
    rows, port = [], 27000  # below the ephemeral range (see run_failover.py)
    for rep in range(a.reps):
        for case in ("on-primary", "split"):
            port += 100
            r = run(case, port, a.seconds)
            r["rep"] = rep
            rows.append(r)
            print(r, flush=True)
    fields = ["case", "rep", "writer_ops_s", "reader_ops_s", "total_ops_s", "reader_stale",
              "reader_errors"]
    with open(a.out, "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=fields)
        w.writeheader()
        for r in rows:
            w.writerow({k: r.get(k) for k in fields})
    shutil.rmtree(WORK, ignore_errors=True)


if __name__ == "__main__":
    main()
