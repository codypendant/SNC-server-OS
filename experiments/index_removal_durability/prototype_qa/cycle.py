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
extra = os.environ.get("EXTRA","").split()
try:
    proc = start(binary, f"{mnt}/data", port, log, shards, extra)
    ths = [threading.Thread(target=writer, args=(i,), daemon=True) for i in range(16)] + \
          [threading.Thread(target=looker, args=(i,), daemon=True) for i in range(16)]
    for t in ths: t.start()
    for cyc in range(12):
        time.sleep(random.random()*0.7)
        sh("fsfreeze", "-f", mnt); frozen=True
        time.sleep(random.random()*1.0)
        sh("fsfreeze", "-u", mnt); frozen=False
    time.sleep(2)
    before = dict(cnt)
    time.sleep(2)
    print(f"seed {seed}: writes={cnt['w']} lookups={cnt['l']} progress_last2s={cnt['l']-before['l']} alive={proc.poll() is None} errors={sorted(set(errors))[:5]} nerr={len(errors)}")
    stop.set(); time.sleep(1)
    cc = Conn(port); fin = [cc.call(lookup_f(9,k,4096), 5) for k in KEYS]
    print("final lookups:", ["HUNG" if r is None else r if r=="EOF" else (r["status"], len(ids(r))) for r in fin])
finally:
    if frozen: subprocess.run(["fsfreeze","-u",mnt])
    if proc: proc.kill(); proc.wait()
    stop.set()
    umount(mnt, loop)
os.system(f"grep -i 'abort\\|snc: index\\|unknown' {work}/server.log")
log.close(); shutil.rmtree(work)
