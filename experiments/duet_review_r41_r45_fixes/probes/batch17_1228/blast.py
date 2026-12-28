#!/usr/bin/env python3
"""Clients that never pause (reads sent in batches, answers drained by a reader): time from SIGTERM to exit.
Usage: blast.py BUILD SERVER RUNS"""
import os, signal, socket, struct, subprocess, sys, threading, time
sys.path.insert(0, "/tmp/duet814/wt/tests")
import witness_state, test_fail_closed as fc  # noqa
from ports import free_ports  # noqa
BUILD, SERVER, RUNS = sys.argv[1], sys.argv[2], int(sys.argv[3])
work = f"/tmp/duet814/run-blast-{os.getpid()}"; os.makedirs(work)
auth = witness_state.Authority(BUILD, work)
base = free_ports(5)[0]
args = ["--shards", "4", "--port", str(base), "--data-dir", f"{work}/d", *auth.args]
def start():
    p = subprocess.Popen([SERVER, *args], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    for line in p.stdout:
        if line.startswith("space uuid "):
            threading.Thread(target=lambda: [None for _ in p.stdout], daemon=True).start(); return p
p = start(); ids = [fc.create_here(base + s) for s in range(4)]
for r in range(RUNS):
    if r: p = start()
    socks = []
    def go(port, oid):
        s = socket.create_connection(("127.0.0.1", port)); socks.append(s)
        batch = struct.pack("<IBBHIIQ16sQ", 48, 1, 0, 0, fc.OP_GET_BALANCE, 0, 1, fc.oid_bytes(oid), 0) * 512
        def rd():
            try:
                while s.recv(1 << 20): pass
            except OSError: pass
        threading.Thread(target=rd, daemon=True).start()
        try:
            while True: s.sendall(batch)
        except OSError: pass
    for c in range(16):
        threading.Thread(target=go, args=(base + c % 4, ids[c % 4]), daemon=True).start()
    time.sleep(1.0)
    t0 = time.time(); p.send_signal(signal.SIGTERM)
    try: code = p.wait(20)
    except subprocess.TimeoutExpired: code = "HUNG>20s"; p.kill(); p.wait()
    print(f"run {r}: exit {code} in {time.time()-t0:.3f}s", flush=True)
    for s in socks:
        try: s.close()
        except OSError: pass
    time.sleep(0.3)
auth.stop()
