"""P9: per-caller order through another shard: one connection to shard 0 pipelines 3,000 requests (deposits,
gets, versioned writes) on an object of shard 1 and one of shard 0, without waiting; each answer by req_id must
be what doing them in order gives, on both engines."""
import sys, os, shutil, random
sys.path.insert(0, "/tmp/duet770/out/probes")
from wire import *
RS = sys.argv[1]
root = "/tmp/duet770/scr/p9"; shutil.rmtree(root, ignore_errors=True); os.makedirs(root)
w = Witness(f"{root}/w")
res = {}
for name, binary in (("cxx", f"{B}/snc_server"), ("rs", RS)):
    os.makedirs(f"{root}/{name}")
    s = Server(binary, 2, w, f"{root}/{name}")
    x = s.call(1, 2, 0, TYPE_ID, args=create_args(0))["id"]  # owned by shard 1
    y = s.call(0, 2, 0, TYPE_ID, args=create_args(0))["id"]  # owned by shard 0
    rng = random.Random(5)
    plan = []
    for i in range(3000):
        tgt = x if rng.random() < 0.7 else y
        k = rng.random()
        flags = 2 if rng.random() < 0.3 else 0  # APPLIED sometimes
        if k < 0.5:
            plan.append((tgt, OP_DEPOSIT, amount_args(rng.randrange(1, 9)), flags, 0))
        elif k < 0.9:
            plan.append((tgt, OP_GET_BALANCE, b"", 0, 0))
        else:
            plan.append((tgt, OP_DEPOSIT, amount_args(1), 0, rng.randrange(1, 40)))  # expected_version
    reqs = {}
    for t, op, a, f, ev in plan:
        r = s.send(0, 1, f, op, target=t, ev=ev, args=a)
        reqs[r] = (t == x, op)
    got = {}
    while len(got) < len(plan):
        a = s.recv(0)
        got[a["req"]] = (a["status"], a["version"], a["body"], bool(a["flags"] & 2))
    seq = [ (reqs[r], got[r]) for r in sorted(got)]
    res[name] = seq
    # order check: versions of x and y never go down in req order among OK answers
    for which in (True, False):
        vs = [g[1] for (isx, op), g in seq if isx == which and g[0] == 0]
        assert all(a <= b for a, b in zip(vs, vs[1:])), (name, which)
    s.stop(15)
w.stop()
diff = [(i, a, b) for i, (a, b) in enumerate(zip(res["cxx"], res["rs"])) if a != b]
print(len(res["cxx"]), "answers each; versions monotone per object on both;", len(diff), "differ")
for d in diff[:10]: print(d)
