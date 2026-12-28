#!/usr/bin/env python3
"""Duet #794 at 3f784625: term in HEALTH and STATUS on each engine, terms 0, 1, 2^64-2, three starts each."""
import os, re, shutil, signal, struct, subprocess, sys, tempfile
T = "/tmp/duet794b/wt/tests"; sys.path.insert(0, T)
BUILD = "/tmp/duet794b/build"
import witness_state, ports
import test_fail_closed as fc
ENG = {"C": f"{BUILD}/snc_server", "R": "/tmp/duet794b/target/release/snc_rs_server"}
work = tempfile.mkdtemp(prefix="t2-", dir="/tmp/duet794b/scratch")
auth = witness_state.Authority(BUILD, work)
def start(eng, d):
    (port,), (admin,) = ports.free_ports(1, 1), ports.free_ports(1)
    args = [ENG[eng], "--shards", "2", "--objects", "1000", "--port", str(port), "--admin-port", str(admin), *auth.args]
    if d: args += ["--data-dir", d]
    p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    for line in p.stdout:
        if line.startswith("snc_server shards="):
            fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
            for _ in range(3): fc.create_here(port)
            got = [re.search(r"(^| )term=(\S+)", fc.ask(admin, v)).group(2) for v in ("HEALTH", "STATUS")]
            p.send_signal(signal.SIGTERM); p.wait(30); return got
    p.wait(30); return ["no start", p.returncode]
def setf(d, val):
    for c in "ab":
        for o in (0, fc.SB_SPACING):
            q = f"{d}/superblock.{c}"
            with open(q, "rb") as f: f.seek(o); b = bytearray(f.read(fc.SB_SLOT))
            if b[:8] != b"SNCSUPR1": continue
            b[56:64] = struct.pack("<Q", val); b[12:16] = bytes(4); b[12:16] = struct.pack("<I", fc.crc32c(bytes(b)))
            fd = os.open(q, os.O_WRONLY); os.pwrite(fd, bytes(b), o); os.close(fd)
def disk_term(d):
    best = None
    for c in "ab":
        for o in (0, fc.SB_SPACING):
            with open(f"{d}/superblock.{c}", "rb") as f: f.seek(o); b = f.read(fc.SB_SLOT)
            if b[:8] == b"SNCSUPR1":
                g, t = struct.unpack_from("<Q", b, 16)[0], struct.unpack_from("<Q", b, 56)[0]
                if best is None or g > best[0]: best = (g, t)
    return best[1]
try:
    print("in memory:", {e: start(e, None) for e in "CR"})
    for maker in "CR":
        for term in (0, 1, 2**64 - 2):
            for runner in "CR":
                if maker == "C" and runner == "R": continue  # Rust refuses C++ dirs (ckpt), known
                d = f"{work}/d{maker}{runner}{term}"
                first = start(maker, d)
                setf(d, term)
                seen = [start(runner, d) for _ in range(3)]
                print(f"dir by {maker}, term {term}, run by {runner}: first {first}, then {seen}, on disk {disk_term(d)}", flush=True)
                shutil.rmtree(d)
finally:
    auth.stop(); shutil.rmtree(work, ignore_errors=True)
