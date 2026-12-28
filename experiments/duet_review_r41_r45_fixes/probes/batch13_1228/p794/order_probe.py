#!/usr/bin/env python3
"""Duet probe for PR #794: superblock terms on dirs written by each engine, started on each engine."""
import os, shutil, signal, socket, struct, subprocess, sys, tempfile, time, hashlib
T = "/tmp/duet794/wt/tests"
sys.path.insert(0, T)
BUILD = "/tmp/duet794/build"
import witness_state, ports
import test_fail_closed as fc
ENG = {"C": f"{BUILD}/snc_server", "R": "/tmp/duet794/target/release/snc_rs_server"}
work = tempfile.mkdtemp(prefix="p794-", dir="/tmp/duet794")
auth = witness_state.Authority(BUILD, work)

def listing(d):
    out = {}
    for root, _, files in os.walk(d):
        for f in files:
            p = os.path.join(root, f)
            if os.path.islink(p): out[os.path.relpath(p, d)] = "link"; continue
            out[os.path.relpath(p, d)] = hashlib.sha256(open(p, "rb").read()).hexdigest()[:12]
    return out

def start(eng, d, extra=()):
    (port,), (admin,) = ports.free_ports(1, 1), ports.free_ports(1)
    args = [ENG[eng], "--shards", "1", "--objects", "1000", "--data-dir", d, "--port", str(port),
            "--admin-port", str(admin), *auth.args, *extra]
    p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    out = ""
    for line in p.stdout:
        out += line
        if line.startswith("space uuid "):
            fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
            h = fc.ask(admin, "HEALTH")
            p.send_signal(signal.SIGTERM); rc = p.wait(30)
            return ("started", rc, h.split(" uuid=")[0], p.stderr.read().strip().splitlines()[-1:] )
    rc = p.wait(30)
    err = p.stderr.read().strip().splitlines()
    return ("refused", rc, err[-1] if err else "")

def slots(d):
    for c in "ab":
        for off in (0, fc.SB_SPACING):
            yield f"{d}/superblock.{c}", off

def rd(path, off):
    with open(path, "rb") as f:
        f.seek(off); return bytearray(f.read(fc.SB_SLOT))

def wr(path, off, b, fix=True):
    if fix:
        b[12:16] = bytes(4); b[12:16] = struct.pack("<I", fc.crc32c(bytes(b)))
    fd = os.open(path, os.O_WRONLY); os.pwrite(fd, bytes(b), off); os.close(fd)

def gen(b): return struct.unpack_from("<Q", b, 16)[0]
def valid(b): return b[:8] == b"SNCSUPR1"

def set_all(d, term):
    for p, o in slots(d):
        b = rd(p, o)
        if valid(b): b[56:64] = struct.pack("<Q", term); wr(p, o, b)

def ranked(d):
    s = [(gen(rd(p, o)), p, o) for p, o in slots(d) if valid(rd(p, o))]
    return sorted(s, reverse=True)

def set_newest(d, term, damage=False):
    _, p, o = ranked(d)[0]
    b = rd(p, o); b[56:64] = struct.pack("<Q", term); wr(p, o, b)
    if damage: b[100] ^= 0xff; wr(p, o, b, fix=False)

def set_older(d, term):
    for _, p, o in ranked(d)[1:]:
        b = rd(p, o); b[56:64] = struct.pack("<Q", term); wr(p, o, b)

def counter_history(d):  # lease_hi=0 plus term max
    for p, o in slots(d):
        b = rd(p, o)
        if valid(b): b[56:64] = struct.pack("<Q", 2**64 - 1); b[72:80] = bytes(8); wr(p, o, b)

M = 2**64 - 1
cases0 = [
    ("term0", lambda d: set_all(d, 0)),
    ("term1", lambda d: set_all(d, 1)),
    ("termMAX-2", lambda d: set_all(d, M - 2)),
    ("termMAX-1(kMaxTerm)", lambda d: set_all(d, M - 1)),
    ("termMAX(2^64-1)", lambda d: set_all(d, M)),
    ("2^63", lambda d: set_all(d, 2**63)),
    ("newest slot only MAX", lambda d: set_newest(d, M)),
    ("newest slot MAX but crc broken", lambda d: set_newest(d, M, damage=True)),
    ("older slots MAX, newest 5", lambda d: (set_all(d, 5), set_older(d, M))),
    ("MAX + lease_hi=0", counter_history),
    ("MAX + role standby", lambda d: (set_all(d, M), open(f"{d}/role", "w").write("standby\n"))),
    ("MAX + io_fence missing", lambda d: (set_all(d, M), os.unlink(f"{d}/io_fence"))),
    ("MAX + wal/x", lambda d: (set_all(d, M), os.mkdir(f"{d}/wal/x"))),
    ("MAX + superblock.b missing", lambda d: (set_all(d, M), os.unlink(f"{d}/superblock.b"))),
]
cases = [
    ("lease_hi=0 + wal/x (term 0)", lambda d: (counter_history(d), set_all(d, 0), os.mkdir(f"{d}/wal/x"))),
    ("role standby + wal/x", lambda d: (open(f"{d}/role", "w").write("standby\n"), os.mkdir(f"{d}/wal/x"))),
    ("MAX + wal/x", lambda d: (set_all(d, M), os.mkdir(f"{d}/wal/x"))),
    ("MAX + wal/s000 segment header damaged", lambda d: (set_all(d, M), [wr_raw(f"{d}/wal/s000/"+sorted(os.listdir(f"{d}/wal/s000"))[0])])),
]
def wr_raw(path):
    fd = os.open(path, os.O_WRONLY); os.pwrite(fd, b"\xff", 2); os.close(fd)
try:
    for maker in "R":
        base = f"{work}/base{maker}"
        r = start(maker, base)
        assert r[0] == "started", r
        for name, mut in cases:
            row = []
            for runner in "CR":
                d = f"{work}/d"
                shutil.copytree(base, d, symlinks=True)
                mut(d)
                before = listing(d)
                r = start(runner, d)
                if r[0] == "refused":
                    after = listing(d)
                    changed = sorted(k for k in set(before) | set(after) if before.get(k) != after.get(k))
                    r = r + (f"changed={changed}",)
                elif "MAX" in name or "2^63" in name or "term" in name:
                    r = r + (f"after: newest term={struct.unpack_from('<Q', rd(ranked(d)[0][1], ranked(d)[0][2]), 56)[0]}",)
                row.append(f"  {runner}: {r}")
                shutil.rmtree(d)
            same = row[0][5:].replace("snc_rs_server", "X").replace("snc_server", "X") == row[1][5:].replace("snc_rs_server", "X").replace("snc_server", "X")
            print(f"[dir by {maker}] {name}  {'SAME' if same else 'DIFFER'}")
            print("\n".join(row))
finally:
    auth.stop()
    shutil.rmtree(work)
