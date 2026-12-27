"""P7: in memory, both engines, 2 shards: admin HEALTH/STATUS, --no-mint-local and near creates (no ID twice,
each found through every port), deletes, restart empty, and odd command lines."""
import sys, os, shutil, socket, time, subprocess
sys.path.insert(0, "/tmp/duet770/out/probes")
from wire import *
RS = sys.argv[1]
CXX = f"{B}/snc_server"
root = "/tmp/duet770/scr/p7"; shutil.rmtree(root, ignore_errors=True); os.makedirs(root)
w = Witness(f"{root}/w")

def admin(port, line):
    t = time.time()
    while True:
        try:
            c = socket.create_connection(("127.0.0.1", port)); break
        except OSError:
            assert time.time() - t < 10; time.sleep(0.05)
    c.sendall(line.encode() + b"\n"); d = b""
    while not d.endswith(b"\n"):
        x = c.recv(4096)
        if not x: break
        d += x
    c.close(); return d.decode().strip()

res = {}
for name, binary in (("cxx", CXX), ("rs", RS)):
    ap = free_ports(1) + 7
    s = Server(binary, 2, w, None, extra=["--no-mint-local", "--admin-port", str(ap)])
    out = {}
    out["health"] = " ".join(k for k in admin(ap, "HEALTH").split() if not k.startswith("leases="))
    out["status"] = " ".join(k for k in admin(ap, "STATUS").split() if not k.startswith("leases="))
    ids = []
    for e in range(2):
        for i in range(200):
            r = s.call(e, 2, 0, TYPE_ID, args=create_args(3)); assert r["status"] == 0; ids.append(r["id"])
    near = []
    for oid in ids[:100]:
        for e in range(2):
            r = s.call(e, 2, 0, TYPE_ID, target=oid, args=create_args(3)); near.append(r["id"]); assert r["status"] == 0
    allids = ids + near
    out["dup"] = len(allids) - len(set(allids))
    out["owners"] = sorted({s.call(0, 1, 0, OP_GET_BALANCE, target=i)["owner"] for i in ids})
    found = [(s.call(e, 1, 0, OP_GET_BALANCE, target=i)["status"], s.call(e, 1, 0, OP_GET_BALANCE, target=i)["flags"] & 1) for i in allids[:50] for e in range(2)]
    out["found"] = sorted(set(found))
    d = [s.call(i % 2, 3, 2 if i % 3 == 0 else 0, target=x) for i, x in enumerate(allids[:30])]
    out["delete"] = sorted({(x["status"], x["flags"] & 1, x["version"]) for x in d})
    g = [s.call(e, 1, 0, OP_GET_BALANCE, target=x) for x in allids[:30] for e in range(2)]
    out["after_delete"] = sorted({(x["status"], x["flags"] & 1) for x in g})
    out["stdout"] = [l for l in s.output().splitlines() if "space uuid" in l or "durability" in l]
    s.stop(15)
    s = Server(binary, 2, w, None)
    out["restart"] = sorted({s.call(0, 1, 0, OP_GET_BALANCE, target=x)["status"] for x in allids[50:150]})
    s.stop(15)
    res[name] = out
for k in res["cxx"]:
    same = res["cxx"][k] == res["rs"][k]
    print(f"{k}: {'same' if same else 'DIFFER'}\n  cxx {res['cxx'][k]}\n  rs  {res['rs'][k]}")
# command lines
for extra in (["--data-dir", ""], ["--space-uuid", "4e" * 16], ["--sb-placement", "unchecked"], ["--group-commit-us", "50"]):
    for name, binary in (("cxx", CXX), ("rs", RS)):
        s = Server(binary, 1, w, None, extra=extra, expect_start=False)
        code = s.wait_exit(2)
        print(f"cmdline {extra} {name}: {'running' if code is None else 'exit %s %s' % (code, s.output().strip().splitlines()[-1:])}")
        if code is None: s.stop()
w.stop()
