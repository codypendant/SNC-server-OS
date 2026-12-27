#!/usr/bin/env python3
"""Duet probe for PR 743 commit 1d613fc2: the shared torn-group vector (tests/vectors/wal_torn.hex) read by
both engines, then written once by the Rust server and read again by the C++ reader (tests/xengine.cpp).

Usage: torn_group.py REPO CXX_BUILD RUST_BIN WORK
"""
import os, socket, struct, subprocess, sys, time, shutil
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
REPO, CXX, RUST, WORK = sys.argv[1:5]
SLOT_1, FILE = 4_202_496, 2 * 4_202_496


def vectors(name):
    out = []
    for line in open(f"{REPO}/tests/vectors/{name}.hex"):
        line = line.rstrip("\n")
        if line.startswith("# "): out.append([line[2:], bytearray()])
        else: out[-1][1] += bytes.fromhex(line)
    return out


def vector(name, label):
    return next(b for l, b in vectors(name) if l.startswith(label))


d = os.path.join(WORK, "torn")
shutil.rmtree(d, ignore_errors=True)
os.makedirs(os.path.join(d, "wal", "s000"))
sb = vector("superblock", "slot 1, generation 1")
for n in ("superblock.a", "superblock.b"):
    with open(os.path.join(d, n), "wb") as f:
        os.posix_fallocate(f.fileno(), 0, FILE); f.seek(SLOT_1); f.write(sb)
open(os.path.join(d, "wal", "s000", "0000000000000001.wal"), "wb").write(vector("wal_torn", ""))


def xread(tag):
    r = subprocess.run([f"{CXX}/xengine", "read", d], capture_output=True, text=True)
    print(f"--- C++ xengine read {tag}: exit {r.returncode}")
    print((r.stdout + r.stderr).strip()[-800:])


xread("(vector as made)")
port = socket.socket(); port.bind(("127.0.0.1", 0)); p = port.getsockname()[1]; port.close()
srv = subprocess.Popen([RUST, "--port", str(p), "--data-dir", d, "--sb-placement", "unchecked"], stderr=subprocess.PIPE)
for _ in range(200):
    try: s = socket.create_connection(("127.0.0.1", p)); break
    except OSError:
        if srv.poll() is not None: print("rust refused:", srv.stderr.read().decode()[-500:]); sys.exit()
        time.sleep(0.05)
args = bytearray(184); struct.pack_into("<qQ", args, 0, 7, 1)
f = struct.pack("<IBBBBII", 48 + 184, 2, 0, 0, 0, 256, 0) + struct.pack("<Q", 1) + b"\0" * 16 + struct.pack("<Q", 0) + bytes(args)
s.sendall(f); h = s.recv(4096)
print("--- Rust server: create status", struct.unpack_from("<H", h, 6)[0])
srv.kill(); srv.wait()
print("--- stream after Rust wrote:", sorted(os.listdir(os.path.join(d, "wal", "s000"))))
xread("(after Rust wrote one record)")
shutil.rmtree(d, ignore_errors=True)
