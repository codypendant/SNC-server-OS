#!/usr/bin/env python3
"""Duet #794 at 3f784625: pairs of damage aimed at the new order (fence wait lists wal/ two levels, then
superblock, term, streams, counter, role, N2). Base dirs written by Rust; each case started on C++ and Rust."""
import os, shutil, signal, struct, subprocess, sys, tempfile, hashlib
T = "/tmp/duet794b/wt/tests"; sys.path.insert(0, T)
BUILD = "/tmp/duet794b/build"
import witness_state, ports
import test_fail_closed as fc
ENG = {"C": f"{BUILD}/snc_server", "R": "/tmp/duet794b/target/release/snc_rs_server"}
work = tempfile.mkdtemp(prefix="o2-", dir="/tmp/duet794b/scratch")
auth = witness_state.Authority(BUILD, work)

def listing(d):
    out = {}
    for root, dirs, files in os.walk(d):
        for f in files + dirs:
            p = os.path.join(root, f); k = os.path.relpath(p, d)
            if os.path.islink(p): out[k] = "link"
            elif os.path.isdir(p): out[k] = "dir"
            elif os.path.isfile(p): out[k] = hashlib.sha256(open(p, "rb").read()).hexdigest()[:12]
            else: out[k] = "other"
    return out

def start(eng, d):
    (port,), (admin,) = ports.free_ports(1, 1), ports.free_ports(1)
    args = [ENG[eng], "--shards", "1", "--objects", "1000", "--data-dir", d, "--port", str(port),
            "--admin-port", str(admin), *auth.args]
    p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    for line in p.stdout:
        if line.startswith("space uuid "):
            fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
            h = fc.ask(admin, "HEALTH"); p.send_signal(signal.SIGTERM); rc = p.wait(30)
            return ("started", rc, h.split(" uuid=")[0])
    rc = p.wait(30); err = p.stderr.read().strip().splitlines()
    return ("refused", rc, err[-1] if err else "")

def slots(d):
    for c in "ab":
        for off in (0, fc.SB_SPACING): yield f"{d}/superblock.{c}", off
def rd(p, o):
    with open(p, "rb") as f: f.seek(o); return bytearray(f.read(fc.SB_SLOT))
def wr(p, o, b):
    b[12:16] = bytes(4); b[12:16] = struct.pack("<I", fc.crc32c(bytes(b)))
    fd = os.open(p, os.O_WRONLY); os.pwrite(fd, bytes(b), o); os.close(fd)
def setf(d, off, val):
    for p, o in slots(d):
        b = rd(p, o)
        if b[:8] == b"SNCSUPR1": b[off:off+8] = struct.pack("<Q", val); wr(p, o, b)
M = 2**64 - 1
term_max = lambda d: setf(d, 56, M)
def zero_sb(d):
    for c in "ab":
        p = f"{d}/superblock.{c}"; fd = os.open(p, os.O_WRONLY); os.pwrite(fd, bytes(os.path.getsize(p)), 0); os.close(fd)
def counter(d): setf(d, 72, 0); setf(d, 64, 0); setf(d, 40, 5)
def n2(d): setf(d, 80, 0)
def role_gone(d): os.unlink(f"{d}/role")
def standby(d): open(f"{d}/role", "w").write("standby\n")
def wal_xdir(d): os.mkdir(f"{d}/wal/x")
def wal_xfile(d): open(f"{d}/wal/x", "w").close()
def stream_subdir(d): os.mkdir(f"{d}/wal/s000/sub")
def stream_xfile(d): open(f"{d}/wal/s000/x", "w").close()
def stream_fifo(d): os.mkfifo(f"{d}/wal/s000/f")
def wal_file(d): shutil.rmtree(f"{d}/wal"); open(f"{d}/wal", "w").close()
def wal_gone(d): shutil.rmtree(f"{d}/wal")
def wal_link(d): os.rename(f"{d}/wal", f"{d}/walx"); os.symlink(f"{d}/walx", f"{d}/wal")
def s000_link(d): os.rename(f"{d}/wal/s000", f"{d}/s000x"); os.symlink(f"{d}/s000x", f"{d}/wal/s000")
def seg_link(d):
    s = f"{d}/wal/s000"; n = sorted(os.listdir(s))[0]; os.rename(f"{s}/{n}", f"{d}/segx"); os.symlink(f"{d}/segx", f"{s}/{n}")
def seg_damage(d):
    s = f"{d}/wal/s000"; n = sorted(os.listdir(s))[0]; fd = os.open(f"{s}/{n}", os.O_WRONLY); os.pwrite(fd, b"\xff", 2); os.close(fd)
def s999(d): os.mkdir(f"{d}/wal/s001")
singles = dict(term_max=term_max, zero_sb=zero_sb, counter=counter, n2=n2, role_gone=role_gone, standby=standby,
               wal_xdir=wal_xdir, wal_xfile=wal_xfile, stream_subdir=stream_subdir, stream_xfile=stream_xfile,
               stream_fifo=stream_fifo, wal_file=wal_file, wal_link=wal_link, s000_link=s000_link, seg_link=seg_link,
               seg_damage=seg_damage, s001=s999)
first = ["term_max", "zero_sb", "counter", "n2", "role_gone", "standby"]
second = ["wal_xdir", "wal_xfile", "stream_subdir", "stream_xfile", "stream_fifo", "wal_file", "wal_link", "s000_link",
          "seg_link", "seg_damage", "s001", "role_gone", "n2", "counter"]
cases = [(a,) for a in singles] + [(a, b) for a in first for b in second if a != b]
norm = lambda s: s.replace("snc_rs_server", "X").replace("snc_server", "X")
diff = 0
try:
    base = f"{work}/base"
    r = start("R", base); assert r[0] == "started", r
    for c in cases:
        row = []
        for runner in "CR":
            d = f"{work}/d"; shutil.copytree(base, d, symlinks=True)
            for k in c: singles[k](d)
            before = listing(d); r = start(runner, d); after = listing(d)
            ch = sorted(k for k in set(before) | set(after) if before.get(k) != after.get(k))
            row.append(r + (f"changed={ch}",))
            for x in ("walx", "s000x", "segx"):
                pass
            shutil.rmtree(d)
        same = norm(str(row[0])) == norm(str(row[1]))
        diff += not same
        print(f"{' + '.join(c)}  {'SAME' if same else 'DIFFER'}\n  C: {row[0]}\n  R: {row[1]}", flush=True)
    print(f"cases {len(cases)}, differ {diff}")
finally:
    auth.stop(); shutil.rmtree(work)
