"""P3-P6: directories across engines and damaged stream sets, at several shards."""
import sys, os, shutil, subprocess, hashlib
sys.path.insert(0, "/tmp/duet770/out/probes")
from wire import *
RS = sys.argv[1]
CXX = f"{B}/snc_server"
root = "/tmp/duet770/scr/p3"; shutil.rmtree(root, ignore_errors=True); os.makedirs(root)
w = Witness(f"{root}/w")

def snap(d):
    out = {}
    for dp, dn, fn in os.walk(d):
        for f in fn:
            p = os.path.join(dp, f)
            out[p] = hashlib.sha256(open(p, "rb").read()).hexdigest()
        for x in dn:
            out[os.path.join(dp, x)] = "dir"
    return out

def fill(s, per=5):
    ids = []
    for e in range(s.shards):
        for i in range(per):
            r = s.call(e, 2, 0, TYPE_ID, args=create_args(7))
            assert r["status"] == 0, r
            ids.append(r["id"])
    return ids

def hw(d):
    return subprocess.run([f"{B}/snc_ctl", "high-water", d], capture_output=True, text=True).stdout.strip()

# P3: C++ writes at 2 shards; Rust opens at 2 and 3.
d = f"{root}/cxx2"; os.makedirs(d)
s = Server(CXX, 2, w, d); fill(s); s.stop(15)
before = snap(d)
for n in (2, 3):
    r = Server(RS, n, w, d, expect_start=False)
    code = r.wait_exit()
    print(f"P3 Rust on a C++ 2-shard dir at {n} shards: exit {code}; {r.output().strip().splitlines()[-1:]}; unchanged={snap(d) == before}")
    if code is None: r.stop()

# P4: next_lease in the superblock after a start at 3 shards, each engine on its own fresh directory.
for name, binary in (("cxx", CXX), ("rs", RS)):
    d = f"{root}/sb3-{name}"; os.makedirs(d)
    s = Server(binary, 3, w, d); fill(s, 2); s.stop(15)
    print(f"P4 {name} 3 shards: {hw(d)}")

# P5: Rust, 2 shards, all objects on shard 1 (created through its port); wal/s001 lost.
d = f"{root}/lost"; os.makedirs(d)
s = Server(RS, 2, w, d)
ids = []
for i in range(5):
    r = s.call(1, 2, 0, TYPE_ID, args=create_args(7)); ids.append(r["id"])
s.stop(15)
print("P5 streams:", sorted(os.listdir(f"{d}/wal")), {x: len(os.listdir(f"{d}/wal/{x}")) for x in os.listdir(f"{d}/wal")})
shutil.rmtree(f"{d}/wal/s001")
d2 = f"{root}/lost-cxx"; shutil.copytree(d, d2)
for name, binary, dd in (("rs", RS, d), ("cxx", CXX, d2)):
    s = Server(binary, 2, w, dd, expect_start=False)
    if s.wait_exit(3) is not None:
        print(f"P5 {name}: refused: {s.output().strip().splitlines()[-1:]}")
        continue
    s.stop(); s = Server(binary, 2, w, dd)
    st = [s.call(0, 1, 0, OP_GET_BALANCE, target=i)["status"] for i in ids]
    print(f"P5 {name}: started; statuses of the 5 acknowledged objects: {st}")
    s.stop(15)

# P6: an empty wal/s256 (C++ kMaxShards is 256) and wal/s1000 beside a good 1-shard space.
for extra in ("s256", "s1000", "s0001"):
    for name, binary in (("rs", RS), ("cxx", CXX)):
        d = f"{root}/x-{extra}-{name}"; os.makedirs(d)
        s = Server(binary, 1, w, d); fill(s, 2); s.stop(15)
        os.makedirs(f"{d}/wal/{extra}")
        s = Server(binary, 1, w, d, expect_start=False)
        code = s.wait_exit(3)
        print(f"P6 {extra} {name}: {'running' if code is None else 'exit %s' % code} {s.output().strip().splitlines()[-1:] if code is not None else ''}")
        if code is None: s.stop()
w.stop()
