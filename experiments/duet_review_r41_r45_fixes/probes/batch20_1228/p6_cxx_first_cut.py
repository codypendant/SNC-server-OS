"""Duet probe p6: a C++ first start killed just before its N-th write-open of superblock.b. What do the four slots hold?
Rule N's proof (PR 827 rev 3): newest valid copy without checkpoint and lease, slot 0 of superblock.b all zero, no record."""
import os, struct, subprocess, sys, tempfile, shutil, glob
sys.path.insert(0, sys.argv[2])
import witness_state
from ports import free_ports
sys.path.insert(0, "/tmp/duet827c/out/probes")
import rulec_check as rc
BUILD = sys.argv[1]
S = 4202496
def slots(d):
    out = []
    for f in ("superblock.a", "superblock.b"):
        b = open(f"{d}/{f}", "rb").read() if os.path.exists(f"{d}/{f}") else b""
        for k in (0, 1):
            s = b[k * S:k * S + 8192]
            if len(s) < 8192: out.append(f"{f}[{k}]: missing"); continue
            if not any(s): out.append(f"{f}[{k}]: ZERO"); continue
            c = bytearray(s); c[12:16] = b"\0" * 4
            ok = s[:8] == b"SNCSUPR1" and rc.crc(bytes(c)) == struct.unpack_from("<I", s, 12)[0]
            g, ck, lo, hi = struct.unpack_from("<Q", s, 16)[0], struct.unpack_from("<Q", s, 48)[0], *struct.unpack_from("<QQ", s, 64)
            out.append(f"{f}[{k}]: {'valid' if ok else 'INVALID'} gen {g} ckpt {ck} lease [{lo},{hi})")
    return out
for n in (1, 2, 3):
    work = tempfile.mkdtemp(prefix="p6-", dir="/tmp/duet827c/work")
    auth = witness_state.Authority(BUILD, work)
    d = f"{work}/d"
    base, (admin,) = free_ports(8)[0], free_ports(1)
    env = dict(os.environ, LD_PRELOAD="/tmp/duet827c/bin/cut_sbb.so", CUT_SBB=str(n))
    p = subprocess.run([f"{BUILD}/snc_server", "--shards", "2", "--port", str(base), "--admin-port", str(admin), "--data-dir", d,
                        *auth.args], env=env, capture_output=True, text=True, timeout=60)
    segs = sorted(os.path.relpath(x, d) for x in glob.glob(f"{d}/wal/*/*")) if os.path.isdir(f"{d}/wal") else []
    print(f"cut before write-open #{n} of superblock.b: exit {p.returncode}; wal: {segs}; ckpt: {os.path.isdir(d + '/ckpt')}")
    for line in slots(d): print("   ", line)
    auth.stop(); shutil.rmtree(work)
