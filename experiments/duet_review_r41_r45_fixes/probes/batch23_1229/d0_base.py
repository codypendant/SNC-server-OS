#!/usr/bin/env python3
"""Duet 837 probe d0: builds a base directory with an engine: run 1 and 2 with checkpoints every CKPT s under deposits,
run 3 killed by SIGKILL under load (1 and 2 stopped by SIGTERM) (each start opens a new segment). Saves acks of each run and a copy
of the directory after each run (base1..3). Usage: d0_base.py WT BUILD SERVER OUT SHARDS CKPT"""
import os, shutil, signal, subprocess, sys, time

WT, BUILD, SRV, OUT, SHARDS, CKPT = sys.argv[1:7]
sys.path.insert(0, f"{WT}/tests")
import witness_state  # noqa
from ports import free_ports, serving  # noqa

os.makedirs(OUT, exist_ok=True)
auth = witness_state.Authority(BUILD, OUT)
log = open(f"{OUT}/server.log", "a")
d = f"{OUT}/d"
try:
    for run, ck in ((1, CKPT), (2, CKPT), (3, CKPT)):
        port = free_ports(1, span=16)[0]
        p = subprocess.Popen([SRV, "--shards", SHARDS, "--port", str(port), "--admin-port", str(port + 15), "--data-dir", d,
                              "--checkpoint-s", ck, *auth.args], stdout=log, stderr=subprocess.STDOUT)
        assert serving(p, [port, port + 15]), open(f"{OUT}/server.log").read()[-500:]
        nb = subprocess.Popen([f"{BUILD}/net_bench", "--port", str(port), "--threads", "2", "--objects", "2000", "--seconds", "2",
                        "--transfer", "0", "--depth", "32", "--reads", "0", "--ack-log", f"{OUT}/acks{run}"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if run < 3:
            nb.wait()
            time.sleep(float(ck) * 3)
            p.send_signal(signal.SIGTERM)
        else:  # killed under load, between checkpoints: the log goes on past the checkpoint's start
            time.sleep(1.6)
            p.send_signal(signal.SIGKILL)
            nb.wait()
        p.wait(60)
        shutil.copytree(d, f"{OUT}/base{run}", symlinks=True)
finally:
    log.close()
    auth.stop()
