import sys, os, time, shutil, signal, subprocess, tempfile, threading, random
sys.path.insert(0, "/tmp/qa36c-work")
from lib import *
binary, shards, seed = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
random.seed(seed)
work = tempfile.mkdtemp(prefix="snc-qa36c-load-")
img, snap, mnt = f"{work}/disk.img", f"{work}/snap.img", f"{work}/mnt"
log = open(f"{work}/server.log", "w")
port = 30000 + (os.getpid()*7) % 3000
sh("truncate", "-s", "1500M", img); sh("mkfs.ext4", "-q", img)
loop = mount(img, mnt)
KEYS = [f"k{i}@x".encode() for i in range(6)]
stop = threading.Event(); errors=[]
lk = threading.Lock(); cnt={"w":0,"l":0}
def writer(i):
    rnd = random.Random(seed*100+i)
    c = Conn(port + i % shards); rid = 1; mine = []
    try:
        while not stop.is_set():
            rid += 1
            op = rnd.random()
            if not mine or op < 0.2:
                r = c.call(create_f(rid, rnd.choice(KEYS)), 30)
                if r is None or r=="EOF": return
                if r["status"]==0: mine.append(r["id"])
            elif op < 0.35:
                oid = mine.pop(rnd.randrange(len(mine)))
                r = c.call(delete_f(rid, oid), 30)
            elif op < 0.9:
                r = c.call(setemail_f(rid, rnd.choice(mine), rnd.choice(KEYS)), 30)
            else:
                r = c.call(deposit_f(rid, rnd.choice(mine)), 30)
            if r is None or r=="EOF": return
            with lk: cnt["w"]+=1
    except Exception as e:
        pass
def looker(i):
    rnd = random.Random(seed*1000+i)
    c = Conn(port + i % shards); rid = 1
    try:
        while not stop.is_set():
            rid += 1
            r = c.call(lookup_f(rid, rnd.choice(KEYS), rnd.choice([1,3,4096])), 30)
            if r is None or r=="EOF": return
            if r["status"] not in (0,): errors.append(("lookup status", r["status"]))
            with lk: cnt["l"]+=1
    except Exception: pass
proc=None; frozen=False
try:
    proc = start(binary, f"{mnt}/data", port, log, shards)
    ths = [threading.Thread(target=writer, args=(i,), daemon=True) for i in range(16)] + \
          [threading.Thread(target=looker, args=(i,), daemon=True) for i in range(8)]
    for t in ths: t.start()
    time.sleep(2 + random.random()*3)
    sh("fsfreeze", "-f", mnt); frozen=True
    shutil.copyfile(img, snap)
    print(f"seed {seed}: frozen after writes={cnt['w']} lookups={cnt['l']} server_alive={proc.poll() is None}")
    time.sleep(0.3)
    conns = [Conn(port + i % shards) for i in range(shards*2)]
    ans, rmap = {}, {}; rid=10
    for k in KEYS:
        for m in (1, 2, 4096):
            for ci,c in enumerate(conns):
                rid+=1; rmap[rid]=(k,m,ci); ans[(k,m,ci)]=None; c.send(lookup_f(rid,k,m))
    end=time.time()+2.5
    while time.time()<end and any(v is None for v in ans.values()):
        for c in conns:
            r=c.recv(0.01)
            if r and r!="EOF": ans[rmap[r["rid"]]]=r
    stop.set()
    proc.send_signal(signal.SIGKILL)
    sh("fsfreeze", "-u", mnt); frozen=False
    proc.wait(30); proc=None
finally:
    if frozen: subprocess.run(["fsfreeze","-u",mnt])
    if proc: proc.kill(); proc.wait()
    stop.set()
    umount(mnt, loop)
loop = mount(snap, mnt)
try:
    proc = start(binary, f"{mnt}/data", port+5, log, shards)
    cc = Conn(port+5); truth={}
    for k in KEYS: truth[k]=ids(cc.call(lookup_f(1,k,4096)))
    proc.kill(); proc.wait()
finally:
    umount(mnt, loop)
bad=0; answered=0
for (k,m,ci),r in ans.items():
    if r is None: continue
    answered+=1
    if r["status"]!=0: print("status", r["status"]); continue
    g=ids(r); t=truth[k]
    if not (set(g)<=set(t) and len(g)==min(m,len(t))):
        bad+=1; print(f"  MISMATCH {k.decode()} max={m} conn={ci}: got {len(g)} truth {len(t)} extra={len(set(g)-set(t))} missing={len(set(t)-set(g))}")
print(f"  post-freeze lookups answered {answered}/{len(ans)}; errors={errors[:3]}; truth={ {k.decode():len(v) for k,v in truth.items()} }")
print("VERDICT:", "VIOLATION" if bad else "held", bad)
os.system(f"grep -i 'abort\\|snc: index' {work}/server.log")
log.close(); shutil.rmtree(work)
