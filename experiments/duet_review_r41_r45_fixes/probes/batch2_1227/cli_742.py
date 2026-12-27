#!/usr/bin/env python3
"""Duet probe, PR 742: the same command lines and admin requests on snc_server (C++) and snc_rs_server; prints
exit status and last stderr line, or, for a server that starts, its admin answers. Usage: cli_742.py BUILD RS WORKTREE"""
import os, socket, subprocess, sys, time, shutil
B, RS, W = sys.argv[1:4]
sys.path.insert(0, f"{W}/tests")
import witness_state
from ports import free_ports
work = "/tmp/duet741/cli742"; shutil.rmtree(work, ignore_errors=True); os.makedirs(work)
auth = witness_state.Authority(B, work)
ENG = {"cxx": f"{B}/snc_server", "rs": RS}

def run(eng, args, env=None, t=4):
    e = dict(os.environ); e.update(env or {})
    p = subprocess.Popen([ENG[eng], *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=e)
    try:
        o, er = p.communicate(timeout=t)
        last = (er.strip().splitlines() or o.strip().splitlines() or [""])[-1]
        return f"exit {p.returncode}: {last[:150]}"
    except subprocess.TimeoutExpired:
        p.kill(); p.communicate(); return "RUNNING"

def ask(port, data, t=3):
    try:
        with socket.create_connection(("127.0.0.1", port), 3) as s:
            s.settimeout(t); s.sendall(data); got = b""
            try:
                while c := s.recv(65536): got += c
            except (ConnectionResetError, socket.timeout): pass
            return got.decode(errors="replace").strip()
    except OSError as e:
        return f"connect error {e}"

def cases(eng):
    d = f"{work}/{eng}"
    base = ["--shards", "1", "--data-dir", d, "--sb-placement", "unchecked"] + auth.args
    out = {}
    for name, extra, env in [
        ("--port 70000 (wraps?)", ["--port", "70000", "--admin-port", "0"], None),
        ("--admin-port 70000", ["--port", str(free_ports(1)[0]), "--admin-port", "70000"], None),
        ("--admin-port -1", ["--port", str(free_ports(1)[0]), "--admin-port", "-1"], None),
        ("--shards 0", ["--shards", "0"], None),
        ("--shards abc", ["--shards", "abc"], None),
        ("--shards 2", ["--shards", "2"], None),
        ("--shards 1x", ["--shards", "1x", "--port", str(free_ports(1)[0])], None),
        ("--objects 0", ["--objects", "0", "--port", str(free_ports(1)[0])], None),
        ("--port abc", ["--port", "abc"], None),
        ("--data-dir ''", ["--data-dir", ""], None),
        ("--data-dir /proc/x (unwritable)", ["--data-dir", "/proc/nonexistent/x"], None),
        ("--lease-authority 0x10", ["--lease-authority", "0x10"], None),
        ("--lease-authority twice, second bad", ["--lease-authority", "zz"], None),
        ("--leases twice", ["--leases", "127.0.0.1:1"], None),
        ("--cpus 0 (waiting)", ["--cpus", "0"], None),
        ("--versions", ["--versions"], None),
        ("--tls-dir x", ["--tls-dir", "/nonexistent"], None),
        ("--cpus then --bogus", ["--cpus", "0", "--bogus"], None),
        ("--bogus then --cpus", ["--bogus", "--cpus", "0"], None),
        ("SNC_TRACE=1", [], {"SNC_TRACE": "1"}),
        ("SNC_CKPT_IO=x", [], {"SNC_CKPT_IO": "x"}),
        ("SNC_DEBUG=1", ["--port", str(free_ports(1)[0])], {"SNC_DEBUG": "1"}),
        ("SNC_HA_KEEP=0", ["--port", str(free_ports(1)[0])], {"SNC_HA_KEEP": "0"}),
    ]:
        out[name] = run(eng, base + extra, env)
        shutil.rmtree(d, ignore_errors=True)
    # --space-uuid of another space on an existing directory
    p, a = free_ports(2)
    pr = subprocess.Popen([ENG[eng], *base, "--port", str(p), "--admin-port", str(a)], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True)
    time.sleep(2.5)
    adm = {}
    for req in [b"HEALTH\n", b"STATUS\n", b"RESOURCES\n", b"GAUGES\n", b"AUDIT\n", b"KEEP\n", b"HEALTH\r\n",
                b"STATUS extra\n", b"\n", b"x" * (64 << 10) + b"\n", b"x" * ((64 << 10) + 1) + b"\n"]:
        adm[req[:20]] = ask(a, req)[:400]
    pr.terminate(); pr.wait()
    out["--space-uuid of another space, existing dir"] = run(eng, base + ["--port", str(free_ports(1)[0]),
                                                                          "--space-uuid", "ab" * 16])
    shutil.rmtree(d, ignore_errors=True)
    return out, adm

try:
    r = {e: cases(e) for e in ("cxx", "rs")}
    for k in r["cxx"][0]:
        c, s = r["cxx"][0][k], r["rs"][0][k]
        print(f"{'SAME' if c.split(':')[0] == s.split(':')[0] else 'DIFF'} {k}\n   cxx: {c}\n   rs : {s}")
    for k in r["cxx"][1]:
        c, s = r["cxx"][1][k], r["rs"][1][k]
        print(f"ADMIN {'SAME' if c == s else 'DIFF'} {k!r}\n   cxx: {c}\n   rs : {s}")
finally:
    auth.stop()
