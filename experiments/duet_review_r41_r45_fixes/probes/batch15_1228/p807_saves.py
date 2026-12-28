"""Duet probe (PR 807): failed saves on both witnesses. For each fault, 6 client threads send PREPARE/ACCEPT with
rising ballots until the witness dies; then: exit status, stderr, files left, and whether any acknowledged
PROMISE/ACCEPTED is missing from the state file (acknowledged but not durable)."""
import os, re, shutil, subprocess, sys, threading, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import wit

ROOT = "/tmp/duet807/probe_run/saves"
SHIM = "/tmp/duet807/out/probes/shim.so"

def hammer(port, stop_after_break, brk):
    acked, lock, ctr = [], threading.Lock(), [100]
    dead = threading.Event()
    def one():
        while not dead.is_set():
            with lock:
                ctr[0] += 1; b = ctr[0]
            line = f"PREPARE debug/a 1 {b} 0 -" if b % 2 else f"ACCEPT debug/a 1 {b} 1 x{b}"
            r = wit.ask(port, line, 2)
            if r.startswith("<") or r == "":
                dead.set(); return
            with lock:
                acked.append((b, line.split()[0], r))
    ts = [threading.Thread(target=one) for _ in range(6)]
    for t in ts: t.start()
    if brk:
        while len(acked) < stop_after_break and not dead.is_set(): time.sleep(0.005)
        brk()
    end = time.time() + 15
    while not dead.is_set() and time.time() < end: time.sleep(0.01)
    dead.set()
    for t in ts: t.join()
    return acked

def check(acked, state):
    if os.path.isdir(state): state += ".was"
    try:
        text = open(state).read()
    except OSError as e:
        return [f"state unreadable: {e}"], None
    m = re.search(r"promised debug/a (\d+)", text); P = int(m[1]) if m else 0
    m = re.search(r"accepted debug/a (\d+)", text); A = int(m[1]) if m else 0
    bad = []
    for b, verb, r in acked:
        if r.startswith("PROMISE") and b > P: bad.append(f"PROMISE {b} > saved promised {P}")
        if r == "ACCEPTED" and (b > P or b > A): bad.append(f"ACCEPTED {b} > saved promised {P}/accepted {A}")
    return bad, (P, A)

def run(name, binary, setup, inject=None, brk_at=0, brk=None):
    d = f"{ROOT}/{name}-{os.path.basename(binary)}"
    shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    env, sdir, after = setup(d)
    state = f"{sdir}/st"
    p, port = wit.start(binary, state, env=env)
    if inject: wit.ask(port, inject)
    acked = hammer(port, brk_at, (lambda: brk(sdir)) if brk else None)
    code, err = wit.finish(p)
    files = sorted(os.listdir(sdir)) if os.path.isdir(sdir) else "?"
    if after: after(sdir)
    bad, saved = check(acked, state)
    err = err.replace(sdir, "DIR").strip()
    ok = sum(1 for a in acked if a[2] in ("ACCEPTED",) or a[2].startswith("PROMISE"))
    return dict(code=code, err=err, files=files, acks=ok, replies=len(acked), saved=saved, bad=bad[:3], nbad=len(bad))

def plain(d):
    return None, d, None

def tmpfs(size):
    def s(d):
        m = f"{d}/m"; os.makedirs(m)
        subprocess.run(["mount", "-t", "tmpfs", "-o", f"size={size}", "tmpfs", m], check=True)
        return None, m, None
    return s

def preload(**kv):
    def s(d):
        return os.environ | {"LD_PRELOAD": SHIM, **kv}, d, None
    return s

def umount(sdir):
    subprocess.run(["umount", "-l", sdir])

FAULTS = []
for i, step in enumerate(["tmp-open", "tmp-write", "tmp-fsync", "rename", "dir-open", "dir-fsync"]):
    FAULTS.append((f"debug-{step}", plain, f"DEBUG FAIL-PERSIST {step} 20", 0, None))

def ro(sdir): subprocess.run(["mount", "-o", "remount,ro", sdir], check=True)
def fill(sdir):
    with open(f"{sdir}/filler", "wb") as f:
        try:
            while True: f.write(b"\0" * 4096); f.flush()
        except OSError: pass
def to_dir(sdir):
    os.rename(f"{sdir}/st", f"{sdir}/st.was"); os.mkdir(f"{sdir}/st"); open(f"{sdir}/st/x", "w").close()
def to_empty_dir(sdir):
    os.rename(f"{sdir}/st", f"{sdir}/st.was"); os.mkdir(f"{sdir}/st")
def tmp_dir(sdir):
    while True:
        try:
            os.mkdir(f"{sdir}/st.tmp"); open(f"{sdir}/st.tmp/x", "w").close(); return
        except FileExistsError:
            time.sleep(0.001)

FAULTS += [
    ("readonly-remount", tmpfs("1m"), None, 30, ro),
    ("disk-full", tmpfs("64k"), None, 30, fill),
    ("state-is-nonempty-dir", plain, None, 30, to_dir),
    ("state-is-empty-dir", plain, None, 30, to_empty_dir),
    ("tmp-is-dir", plain, None, 30, tmp_dir),
    ("fsync-file-EIO", preload(FSYNC_FAIL="25", FSYNC_KIND="file"), None, 0, None),
    ("fsync-dir-EIO", preload(FSYNC_FAIL="25", FSYNC_KIND="dir"), None, 0, None),
    ("close-tmp-EIO", preload(CLOSE_FAIL="1"), None, 0, None),
]

if __name__ == "__main__":
    want = sys.argv[1:]
    for name, setup, inject, at, brk in FAULTS:
        if want and name not in want: continue
        res = []
        for b in (wit.CXX, wit.RS):
            r = run(name, b, setup, inject, at, brk)
            res.append(r)
            print(f"{name} {os.path.basename(b)}: exit={r['code']} acks={r['acks']}/{r['replies']} saved={r['saved']} "
                  f"durability_violations={r['nbad']} {r['bad']} files={r['files']}\n    stderr: {r['err']!r}", flush=True)
        for b in (wit.CXX, wit.RS):
            d = f"{ROOT}/{name}-{os.path.basename(b)}/m"
            if os.path.ismount(d): umount(d)
        same = (res[0]["code"], res[0]["err"]) == (res[1]["code"], res[1]["err"])
        print(f"  => {'SAME' if same else 'DIFFERENT'} exit+text\n", flush=True)
