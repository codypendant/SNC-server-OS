# Probe: LEASES TAKE from 6 clients while the WHOLE group is kill -9'd at once, repeatedly.
# Checks: no lease granted twice, one identity, grants >= 2^32, across both mixes.
import os, random, signal, socket, subprocess, sys, threading, time, shutil
CXX, RS, work, seed = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
random.seed(seed)
def free():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p
def ask(port, line, t=4):
    try:
        s = socket.create_connection(("127.0.0.1", port), timeout=t); s.settimeout(t)
        s.sendall(line.encode() + b"\n"); buf = b""
        while not buf.endswith(b"\n"):
            d = s.recv(4096)
            if not d: break
            buf += d
        s.close(); return buf.decode(errors="replace").strip() if buf.endswith(b"\n") else None
    except OSError: return None
def run(bins, dur):
    shutil.rmtree(work, ignore_errors=True); os.makedirs(work)
    ports = [free() for _ in bins]; peers = ",".join(f"127.0.0.1:{p}" for p in ports)
    procs = [None]*3
    def start(i):
        st = f"{work}/w{i}"
        a = [bins[i], "--port", str(ports[i]), "--host", "127.0.0.1", "--id", str(i), "--peers", peers, "--state", st, "--debug", "1"]
        if not os.path.exists(st): a += ["--new-state", "1"]
        procs[i] = subprocess.Popen(a, stdout=subprocess.DEVNULL, stderr=open(f"{work}/err{i}", "a"))
    for i in range(3): start(i)
    time.sleep(0.3)
    grants, stop, lock = [], False, threading.Lock()
    def client(c):
        r = random.Random(seed * 100 + c)
        while not stop:
            p = ports[r.randrange(3)]
            if r.random() < 0.1: ask(p, "DEBUG SKIP-COMMIT 1", 1)
            n = r.choice([1, 2, 7, 65536])
            line = "LEASES ID" if r.random() < 0.1 else f"LEASES TAKE {n}"
            rep = ask(p, line)
            if rep is None: continue
            w = rep.split()
            with lock:
                if w[0] == "BLOCK":
                    assert int(w[2]) - int(w[1]) == n, rep; grants.append((int(w[1]), int(w[2]), w[3]))
                elif w[0] == "ID": grants.append((0, 0, w[1]))
                elif rep not in ("NO no quorum",): print("other reply:", rep)
    ts = [threading.Thread(target=client, args=(c,)) for c in range(6)]
    for t in ts: t.start()
    end, crashes = time.time() + dur, 0
    while time.time() < end:
        time.sleep(random.uniform(0.05, 0.4))
        for p in procs: p.send_signal(signal.SIGKILL)
        for p in procs: p.wait()
        crashes += 1
        for i in random.sample(range(3), 3): start(i)
    stop = True
    for t in ts: t.join()
    for p in procs: p.kill(); p.wait()
    ids = {g[2] for g in grants}
    b = sorted(g for g in grants if g[1])
    bad = [(x, y) for x, y in zip(b, b[1:]) if x[1] > y[0]]
    print(f"bins={[os.path.basename(x) for x in bins]} grants={len(grants)} blocks={len(b)} crashes={crashes} ids={len(ids)} overlaps={len(bad)} min_lo={b[0][0] if b else None}")
    assert len(ids) == 1 and not bad and b and b[0][0] >= 1 << 32, bad[:3]
run([CXX, RS, CXX], 20)
run([RS, CXX, RS], 20)
run([RS, RS, RS], 15)
