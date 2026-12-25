import os, shutil, sys, time
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tests"))
sys.argv = ["x", os.path.join(ROOT, "build")]
import test_afr_r33 as t

OUT = os.environ.get("DIAG_OUT", "/tmp/t11diag")
os.makedirs(OUT, exist_ok=True)
P = t.af.Proc
made = []


class Q(P):
    def __init__(s, a):
        P.__init__(s, a)
        made.append(s)


t.af.Proc = Q
orig = t.tear_closing_record
st = {}


def head(path, n=65536):
    with open(path, "rb") as f:
        return f.read(n)


def tear(d):
    seg = sorted(os.listdir(f"{d}/wal/s000"))
    st["dir"] = d
    st["ls"] = [(x, os.path.getsize(f"{d}/wal/s000/{x}")) for x in seg] + sorted(os.listdir(d)) + sorted(os.listdir(f"{d}/ckpt"))
    st["pre"] = {x: head(f"{d}/wal/s000/{x}") for x in seg if x.endswith(".wal")}
    st["recs"] = t.records(d)
    h = orig(d)
    st["post"] = {x: head(f"{d}/wal/s000/{x}") for x in seg if x.endswith(".wal")}
    st["recs_post"] = t.records(d)
    st["hole"] = h
    return h


t.tear_closing_record = tear
n = int(os.environ.get("N", "50"))
fails = 0
for i in range(n):
    made.clear()
    st.clear()
    t0 = time.time()
    real_rmtree = shutil.rmtree

    deferred = []

    def keep_on_fail(p, ignore_errors=False):
        deferred.append(p)

    try:
        try:
            if os.environ.get("FULL"):
                t.tear_closing_record = orig
                t.main()
                for v in ("alone", "sync", "heal"):
                    t.t2(v)
                t.tear_closing_record = tear
                made.clear()
            shutil.rmtree = keep_on_fail
            t.t11()
        except Exception as e:
            st["failed"] = True
            fails += 1
            d = f"{OUT}/fail-{os.getpid()}-{i}"
            os.makedirs(d)
            with open(f"{d}/info.txt", "w") as f:
                f.write(repr(e)[:4000] + "\n")
                for k in ("hole", "ls", "recs", "recs_post"):
                    f.write(f"{k}: {st.get(k)!r}\n")
                if "dir" in st:
                    f.write(f"recs_now: {t.records(st['dir'])!r}\n")
                for j, p in enumerate(made):
                    f.write(f"--- proc {j}: {' '.join(p.p.args)}\n{p.text()}\n")
            for k in ("pre", "post"):
                for x, b in st.get(k, {}).items():
                    open(f"{d}/{k}-{x}", "wb").write(b)
            if "dir" in st:
                shutil.copytree(st["dir"], f"{d}/sdir", ignore=shutil.ignore_patterns("spare.tmp"))
                for x in os.listdir(f"{d}/sdir/wal/s000"):
                    pth = f"{d}/sdir/wal/s000/{x}"
                    b = head(pth)
                    open(pth, "wb").write(b)
                for x in ("superblock.a", "superblock.b"):
                    if os.path.exists(f"{d}/sdir/{x}"):
                        os.truncate(f"{d}/sdir/{x}", 65536)
            print(f"FAIL {i} {repr(e)[:200]}", flush=True)
    finally:
        shutil.rmtree = real_rmtree
        for p in deferred:
            real_rmtree(p, ignore_errors=True)
    print(f"run {i} {time.time() - t0:.1f}s", flush=True)
print(f"fails {fails} of {n}", flush=True)
