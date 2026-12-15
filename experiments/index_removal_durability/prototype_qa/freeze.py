import sys, os, time, shutil, signal, subprocess, tempfile
sys.path.insert(0, "/tmp/qa36c-work")
from lib import *
binary, shards, mode = sys.argv[1], int(sys.argv[2]), sys.argv[3]
work = tempfile.mkdtemp(prefix="snc-qa36c-")
img, snap, mnt = f"{work}/disk.img", f"{work}/snap.img", f"{work}/mnt"
log = open(f"{work}/server.log", "w")
port = 30000 + os.getpid() % 3000
sh("truncate", "-s", "1500M", img); sh("mkfs.ext4", "-q", img)
loop = mount(img, mnt)
rid = [100]
def nr(): rid[0]+=1; return rid[0]
proc=None; frozen=False
held = {}  # label -> (conn, maxr)
def mk(c, email):
    r = c.call(create_f(nr(), email)); assert r and r["status"]==0 and r["durable"], r; return r["id"]
try:
    proc = start(binary, f"{mnt}/data", port, log, shards, os.environ.get("EXTRA","").split())
    c0 = Conn(port)
    acc = {}
    acc["A1"] = mk(c0, b"e1@x")
    acc["D2"] = mk(c0, b"e2@x")
    acc["e3"] = [mk(c0, b"e3@x") for _ in range(40)]
    acc["e4"] = [mk(c0, b"e4@x") for _ in range(10)]
    acc["e5"] = [mk(c0, b"e5@x") for _ in range(3)]
    acc["e7"] = mk(c0, b"e7@x")
    acc["X8"] = mk(c0, b"e8@x")
    acc["e9"] = [mk(c0, b"e9@x") for _ in range(2)]
    conns = [Conn(port + i % shards) for i in range(12)]
    sh("fsfreeze", "-f", mnt); frozen=True
    shutil.copyfile(img, snap)
    print("frozen; image taken")
    w = [Conn(port) for _ in range(8)]
    w[0].send(setemail_f(nr(), acc["A1"], b"e1b@x")); w[0].send(setemail_f(nr(), acc["A1"], b"e1@x"))
    w[1].send(delete_f(nr(), acc["D2"])); w[1].send(create_f(nr(), b"e2@x"))
    w[2].send(setemail_f(nr(), acc["e3"][17], b"e3z@x"))
    w[3].send(setemail_f(nr(), acc["e4"][0], b"e4z@x"))
    w[4].send(create_f(nr(), b"e7@x"))
    w[5].send(setemail_f(nr(), acc["X8"], b"e8b@x")); w[5].send(delete_f(nr(), acc["X8"]))
    w[6].send(deposit_f(nr(), acc["e9"][1]))
    time.sleep(0.5)
    for i,c in enumerate(w):
        r = c.recv(0.1)
        if r is not None: print(f"  write conn {i} answered while frozen: {r['status']} durable={r['durable']}")
    keys = [(b"e1@x",4096),(b"e1b@x",4096),(b"e2@x",4096),(b"e3@x",4096),(b"e3@x",5),(b"e3z@x",4096),(b"e4@x",2),(b"e4@x",4096),
            (b"e4z@x",4096),(b"e5@x",4096),(b"e5@x",1),(b"e7@x",4096),(b"e8@x",4096),(b"e8b@x",4096),(b"e9@x",4096),(b"e9@x",1),(b"nobody@x",4096)]
    answers = {}
    rmap = {}
    for k,m in keys:
        for ci,c in enumerate(conns):
            q = nr(); rmap[q] = (k,m,ci); answers[(k,m,ci)] = None
            c.send(lookup_f(q, k, m))
    def drain(timeout):
        end = time.time()+timeout
        while time.time() < end and any(v is None for v in answers.values()):
            for c in conns:
                r = c.recv(0.01)
                if r and r != "EOF": answers[rmap[r["rid"]]] = r
    drain(2.5)
    for k,m in keys:
        res = [answers[(k,m,ci)] for ci in range(len(conns))]
        ans = [r for r in res if r is not None]
        print(f"  frozen INDEX {k.decode():9s} max={m:<5d}: answered {len(ans)}/{len(conns)}" + (f" statuses={sorted(set(r['status'] for r in ans))} sizes={sorted(set(len(ids(r)) for r in ans))}" if ans else ""))
    if mode == "thaw":
        sh("fsfreeze", "-u", mnt); frozen=False
        t0=time.time()
        late = {}
        drain(15)
        print(f"held lookups drained in {time.time()-t0:.2f}s; unanswered={sum(v is None for v in answers.values())}")
        for i,c in enumerate(w):
            while True:
                r = c.recv(1)
                if r is None or r=="EOF": break
        print(f"thawed; collected in {time.time()-t0:.2f}s")
        truth = {}
        cc = Conn(port)
        for k,m in keys:
            truth[k] = ids(cc.call(lookup_f(nr(), k, 4096)))
    else:
        proc.send_signal(signal.SIGKILL)
        sh("fsfreeze", "-u", mnt); frozen=False
        proc.wait(30); proc=None
finally:
    if frozen: subprocess.run(["fsfreeze","-u",mnt])
    if proc and mode!="thaw": proc.kill(); proc.wait()
if mode == "thaw":
    proc.kill(); proc.wait()
    umount(mnt, loop)
else:
    umount(mnt, loop)
    loop = mount(snap, mnt)
    try:
        proc = start(binary, f"{mnt}/data", port+1, log, shards)
        cc = Conn(port+1); truth={}
        for k,m in keys: truth[k] = ids(cc.call(lookup_f(nr(), k, 4096)))
        proc.kill(); proc.wait()
    finally:
        umount(mnt, loop)
bad = 0
for (k,m,ci),r in answers.items():
    if r is None:
        if mode == "thaw": print(f"  UNANSWERED {k} max={m} conn={ci}"); bad+=1
        continue
    if r=="EOF": print(f"  EOF {k}"); bad+=1; continue
    if r["status"]!=0: print(f"  status {r['status']} {k} m={m}"); continue
    got = ids(r); t = truth[k]
    ok = set(got) <= set(t) and len(got) == min(m, len(t))
    if not ok:
        bad+=1; print(f"  MISMATCH {k.decode()} max={m} conn={ci}: answered {len(got)} truth {len(t)} extra={len(set(got)-set(t))} missing={len(set(t)-set(got))}")
print("truth sizes:", {k.decode(): len(v) for k,v in truth.items()})
print("VERDICT:", "VIOLATION/ISSUE" if bad else "held", bad)
log.close()
os.system(f"tail -5 {work}/server.log")
shutil.rmtree(work)
