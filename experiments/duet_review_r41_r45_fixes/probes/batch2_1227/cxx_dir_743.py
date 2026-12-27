#!/usr/bin/env python3
"""Duet probe, PR 743: a directory written by a real C++ snc_server (one shard, lease authority from a real
snc_witness), then snc_rs_server on it: refused? Also: each engine running while the other tries the same dir."""
import os, subprocess, sys, time, shutil
B, RS, W = sys.argv[1], sys.argv[2], sys.argv[3]   # C++ build dir, snc_rs_server, worktree
sys.path.insert(0, f"{W}/tests")
import witness_state
work = "/tmp/duet741/cxxdir"; shutil.rmtree(work, ignore_errors=True); os.makedirs(work)
wp, cp, ap = 39301, 39302, 39303
wit = subprocess.Popen(witness_state.lease_authority(B, str(wp), f"{work}/wstate"), stdout=open(f"{work}/w.log", "w"),
                       stderr=subprocess.STDOUT)
ident = witness_state.authority_id(B, wp)
def cxx(d):
    return subprocess.Popen([f"{B}/snc_server", "--shards", "1", "--objects", "1000", "--port", str(cp), "--admin-port",
                             str(ap), "--leases", f"127.0.0.1:{wp}", "--lease-authority", ident, "--data-dir", d,
                             "--sb-placement", "unchecked"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
def rs(d, port=39304, t=3):
    p = subprocess.Popen([RS, "--port", str(port), "--sb-placement", "unchecked", "--data-dir", d],
                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        out, _ = p.communicate(timeout=t); return f"EXIT {p.returncode}: {out.strip().splitlines()[-1] if out.strip() else ''}"
    except subprocess.TimeoutExpired:
        p.kill(); out, _ = p.communicate(); return f"RUNNING (killed): {out.strip()}"
d = f"{work}/data"
c = cxx(d); time.sleep(3)
print("C++ alive after 3 s:", c.poll() is None)
print("Rust while C++ runs:", rs(d))
c.terminate(); out = c.communicate()[0]; print("C++ exit", c.returncode)
print("C++ dir contents:", sorted(os.listdir(d)), sorted(os.listdir(f"{d}/wal")) if os.path.isdir(f"{d}/wal") else None)
print("Rust on C++ dir after stop:", rs(d))
print("C++ dir contents after Rust:", sorted(os.listdir(d)))
# C++ while Rust runs on a Rust dir
rd = f"{work}/rdata"
r = subprocess.Popen([RS, "--port", "39305", "--sb-placement", "unchecked", "--data-dir", rd], stdout=subprocess.PIPE,
                     stderr=subprocess.STDOUT, text=True); time.sleep(1.5)
c = cxx(rd)
try:
    o, _ = c.communicate(timeout=10); print("C++ while Rust runs: exit", c.returncode, o.strip().splitlines()[-1:])
except subprocess.TimeoutExpired:
    c.kill(); print("C++ while Rust runs: STILL RUNNING (bad)")
r.kill(); r.wait()
wit.kill(); wit.wait()
