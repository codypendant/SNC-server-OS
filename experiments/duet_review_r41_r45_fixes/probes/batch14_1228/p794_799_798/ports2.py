#!/usr/bin/env python3
"""Duet #794 at 3f784625: ports before the directory. Each case on C++ and Rust: exit, last stderr line, files made."""
import os, shutil, signal, socket, struct, subprocess, sys, tempfile, hashlib, time
T = "/tmp/duet794b/wt/tests"; sys.path.insert(0, T)
BUILD = "/tmp/duet794b/build"
import witness_state, ports
import test_fail_closed as fc
ENG = {"C": f"{BUILD}/snc_server", "R": "/tmp/duet794b/target/release/snc_rs_server"}
work = tempfile.mkdtemp(prefix="p2-", dir="/tmp/duet794b/scratch")
auth = witness_state.Authority(BUILD, work)
import re
norm = lambda s: re.sub(r":\d+", ":P", s.replace("snc_rs_server", "X").replace("snc_server", "X").replace(work, "W"))

def listing(d):
    if not os.path.exists(d): return "absent"
    if not os.path.isdir(d): return "a file"
    out = []
    for root, dirs, files in os.walk(d):
        for f in sorted(files + dirs): out.append(os.path.relpath(os.path.join(root, f), d))
    return sorted(out)

def hold(p):
    s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("127.0.0.1", p)); s.listen(1); return s

def run(eng, d, port, admin, extra=(), shards=1, wait_admin=False):
    args = [ENG[eng], "--shards", str(shards), "--objects", "1000", "--port", str(port), *auth.args, *extra]
    if d: args += ["--data-dir", d]
    if admin is not None: args += ["--admin-port", str(admin)]
    p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        out, err = p.communicate(timeout=8)
        return ("exit", p.returncode, (err.strip().splitlines() or [""])[-1])
    except subprocess.TimeoutExpired:
        p.send_signal(signal.SIGTERM); out, err = p.communicate(timeout=30)
        return ("ran", p.returncode, (err.strip().splitlines() or [""])[-1])

def setf(d, off, val):
    for c in "ab":
        for o in (0, fc.SB_SPACING):
            p = f"{d}/superblock.{c}"
            with open(p, "rb") as f: f.seek(o); b = bytearray(f.read(fc.SB_SLOT))
            if b[:8] != b"SNCSUPR1": continue
            b[off:off+8] = struct.pack("<Q", val); b[12:16] = bytes(4); b[12:16] = struct.pack("<I", fc.crc32c(bytes(b)))
            fd = os.open(p, os.O_WRONLY); os.pwrite(fd, bytes(b), o); os.close(fd)

def base_dir():
    d = f"{work}/base"
    if not os.path.exists(d):
        (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
        r = run("R", d, p, a); assert r[0] == "ran", r
    return d

def case(name, prep):
    row = {}
    for eng in "CR":
        d, port, admin, extra, shards, socks = prep(eng)
        r = run(eng, d, port, admin, extra, shards)
        row[eng] = (r, listing(d) if d else "-")
        for s in socks: s.close()
        if d and os.path.isdir(d): shutil.rmtree(d)
        elif d and os.path.exists(d): os.unlink(d)
        for x in ("audit",):
            if os.path.exists(f"{work}/{x}"): shutil.rmtree(f"{work}/{x}")
    same = norm(str(row["C"])) == norm(str(row["R"]))
    print(f"{name}  {'SAME' if same else 'DIFFER'}")
    for e in "CR": print(f"  {e}: {norm(str(row[e][0]))}\n     files: {row[e][1]}")
    sys.stdout.flush()

def fresh(eng):
    (p,), (a,) = ports.free_ports(2, 1)[:1], ports.free_ports(1)
    return p, a

def copy(term=None, lock=False):
    d = f"{work}/d"; shutil.copytree(base_dir(), d)
    if term is not None: setf(d, 56, term)
    return d

def c_client_taken_new(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return f"{work}/new", p, a, (), 1, [hold(p)]
def c_admin_taken_new(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return f"{work}/new", p, a, (), 1, [hold(a)]
def c_both_taken_new(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return f"{work}/new", p, a, (), 1, [hold(a), hold(p)]
def c_second_shard_taken_new(eng):
    (p,), (a,) = ports.free_ports(1, 2), ports.free_ports(1)
    return f"{work}/new", p, a, (), 2, [hold(p + 1)]
def c_client_taken_termmax(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return copy(2**64 - 1), p, a, (), 1, [hold(p)]
def c_admin_taken_termmax(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return copy(2**64 - 1), p, a, (), 1, [hold(a)]
def c_client_taken_zero_sb(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    d = copy()
    for c in "ab":
        q = f"{d}/superblock.{c}"; fd = os.open(q, os.O_WRONLY); os.pwrite(fd, bytes(os.path.getsize(q)), 0); os.close(fd)
    return d, p, a, (), 1, [hold(p)]
def c_client_taken_space_uuid_new(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return f"{work}/new", p, a, ("--space-uuid", "4e" * 16), 1, [hold(p)]
def c_client_taken_audit_in_dir(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    d = copy(); os.mkdir(f"{d}/aud")
    return d, p, a, ("--audit-dir", f"{d}/aud"), 1, [hold(p)]
def c_client_taken_dir_is_file(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    d = f"{work}/new"; open(d, "w").close()
    return d, p, a, (), 1, [hold(p)]
def c_client_taken_cpus(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return f"{work}/new", p, a, ("--cpus", ",".join(["0"] * 257)), 1, [hold(p)]
def c_port_65535_two_shards(eng):
    (a,) = ports.free_ports(1)
    return f"{work}/new", 65535, a, (), 2, []
def c_client_taken_parent_missing(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return f"{work}/nope/new", p, a, (), 1, [hold(p)]
def c_client_taken_in_memory(eng):
    (p,), (a,) = ports.free_ports(1, 1), ports.free_ports(1)
    return None, p, a, (), 1, [hold(p)]

try:
    for n, f in list(globals().items()):
        if n.startswith("c_"): case(n[2:], f)
finally:
    auth.stop(); shutil.rmtree(work, ignore_errors=True)
