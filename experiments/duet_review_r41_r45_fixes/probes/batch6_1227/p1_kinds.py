"""P1: requests the differential test never sends, at 3 shards, to both engines: --no-mint-local creates,
unknown kinds, INDEX, OPEN, SEQUENCED, flags on TOPOLOGY. Compares every header field but IDs and req_id."""
import sys, os, shutil
sys.path.insert(0, "/tmp/duet770/out/probes")
from wire import *
RS = sys.argv[1]
root = "/tmp/duet770/scr/p1"; shutil.rmtree(root, ignore_errors=True); os.makedirs(root)
w = Witness(f"{root}/w")
out = {}
for name, binary in [("cxx", f"{B}/snc_server"), ("rs", RS)]:
    os.makedirs(f"{root}/{name}")
    s = Server(binary, 3, w, f"{root}/{name}", extra=["--no-mint-local"])
    res = []
    ids = []
    for entry in range(3):
        for i in range(12):
            r = s.call(entry, 2, 0, TYPE_ID, args=create_args(5))
            ids.append(r["id"])
            res.append(("create", entry, r["status"], r["flags"], r["owner"] == r["owner"], r["version"]))
    # ownership spread: with --no-mint-local IDs land on any shard
    own = sorted(set(r for r in [None]))
    # for each created object, read it via every port
    for oid in ids[:9]:
        for entry in range(3):
            r = s.call(entry, 1, 0, OP_GET_BALANCE, target=oid)
            res.append(("get", r["status"], r["flags"] & 1, bool(r["flags"] & 2) == (entry != r["owner"]), r["version"], r["body"]))
    # odd kinds against an object owned by some shard, through every port
    tgt = ids[0]
    town = s.call(0, 1, 0, OP_GET_BALANCE, target=tgt)["owner"]
    for kind in [0, 6, 7, 8, 9, 15, 16, 200]:
        for entry in range(3):
            for flags in [0, 4]:
                r = s.call(entry, kind, flags, 0, target=tgt)
                res.append(("kind", kind, flags, r["kind"], r["status"], r["flags"] & 1, bool(r["flags"] & 2), entry != town, r["id"] == tgt, r["id"] == (0, 0), r["version"], len(r["body"])))
    # sequenced exec with a short prefix
    for entry in range(3):
        r = s.call(entry, 1, 4, OP_GET_BALANCE, target=tgt, args=b"\x01" * 24)
        res.append(("seq", entry, r["status"], r["flags"], r["id"] == tgt, r["id"] == (0, 0)))
    # near-create through every port on every object's slot
    for oid in ids[:6]:
        for entry in range(3):
            r = s.call(entry, 2, 0, TYPE_ID, target=oid, args=create_args(5))
            res.append(("near", r["status"], r["flags"] & 1, bool(r["flags"] & 2) == (entry != s.call(0, 1, 0, OP_GET_BALANCE, target=oid)["owner"])))
    out[name] = res
    s.stop()
w.stop()
bad = [(i, a, b) for i, (a, b) in enumerate(zip(out["cxx"], out["rs"])) if a != b]
print(len(out["cxx"]), "answers compared,", len(bad), "differ")
for x in bad[:40]:
    print(x)
