#!/usr/bin/env python3
"""Duet 837 probe x1: C++ writes 2 shards (checkpoints), C++ changes to N shards (slot-map epoch 2), Rust starts it
with N, reads everything, writes with checkpoints, C++ starts that and reads everything; TOPOLOGY of each start.
Usage: x1_epoch.py WT BUILD RSBIN N"""
import os, shutil, signal, socket, subprocess, sys, time

WT, BUILD, RS, N = sys.argv[1:5]
sys.path.insert(0, f"{WT}/tests")
sys.path.insert(0, f"{WT}/bench/durability")
import witness_state  # noqa
from ports import free_ports, serving  # noqa
from snc import bounds, judge, read_all  # noqa

work = f"/tmp/duet837/work/x1-{N}"
shutil.rmtree(work, ignore_errors=True)
os.makedirs(work)
auth = witness_state.Authority(BUILD, work)
d = f"{work}/d"
CX = f"{BUILD}/snc_server"
acks = []


def admin(port, cmd):
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.sendall(cmd.encode() + b"\n")
        return s.makefile().readline().strip()


def step(binary, shards, write, ck="0.2"):
    port = free_ports(1, span=16)[0]
    log = open(f"{work}/server.log", "a")
    p = subprocess.Popen([binary, "--shards", shards, "--port", str(port), "--admin-port", str(port + 15), "--data-dir", d,
                          "--checkpoint-s", ck, *auth.args], stdout=log, stderr=subprocess.STDOUT)
    name = os.path.basename(binary)
    if not serving(p, [port, port + 15]):
        p.kill(); p.wait()
        print(f"{name} --shards {shards}: REFUSED", open(f"{work}/server.log").read().strip().splitlines()[-1])
        return False
    topo = admin(port + 15, "TOPOLOGY")
    far = time.time_ns() + 10**18
    nbad = 0
    for a in acks:
        acc, total, _ = bounds(a, far, far, 1000, far)
        nbad += len(judge(acc, total, read_all(port, sorted(acc)), 1000))
    if write:
        a = f"{work}/acks{len(acks)}"
        subprocess.run([f"{BUILD}/net_bench", "--port", str(port), "--threads", "2", "--objects", "2000", "--seconds", "1.5",
                        "--transfer", "0", "--depth", "32", "--reads", "0", "--ack-log", a], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=120)
        acks.append(a)
        time.sleep(0.8)
    p.send_signal(signal.SIGTERM)
    p.wait(60)
    ck_dirs = os.listdir(f"{d}/ckpt")
    import struct
    mb = open(f"{d}/ckpt/{sorted(ck_dirs)[-1]}/manifest", "rb").read()
    ck_dirs = [ck_dirs, "manifest epoch", struct.unpack_from("<I", mb, 36)[0], "parts bytes", [struct.unpack_from("<Q", mb, len(mb) - 4 - 26 * (i + 1) + 2 + 8)[0] for i in range(struct.unpack_from("<H", mb, 34)[0])]]
    print(f"{name} --shards {shards}: started, bad accounts {nbad} of earlier runs; ckpt {ck_dirs}", flush=True)
    return True


try:
    step(CX, "2", True)
    step(CX, N, False)        # the shard-count change, epoch 2
    step(RS, N, True)         # Rust on C++'s epoch-2 checkpoint, writes and checkpoints
    step(CX, N, True)         # C++ on Rust's checkpoint
    step(RS, N, False)
    step(RS, "2", False)      # another count: Rust refuses until slice D
finally:
    auth.stop()
