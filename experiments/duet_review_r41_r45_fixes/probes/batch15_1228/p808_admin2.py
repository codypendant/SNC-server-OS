"""Duet probe (PR 808), part 2: bursts of 1200 silent admin connections (3 times) and 30 STATUS sent at once
(1 ms apart) to a stalled server: queue order. usage: p808_admin2.py BUILD ENGINE..."""
import os, re, socket, subprocess, sys, tempfile, threading, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from p808_admin import ask, health, witness_state, ports
BUILD = sys.argv[1]

def run(engine, work, auth):
    port, admin = ports.free_ports(2)
    log = open(f"{work}/{os.path.basename(engine)}.log", "w")
    p = subprocess.Popen([engine, "--shards", "2", "--port", str(port), "--admin-port", str(admin), "--debug-admin",
                          *auth.args], stdout=log, stderr=log)
    end = time.time() + 20
    while time.time() < end and not ask(admin, "HEALTH", 1)[0].startswith("role="): time.sleep(0.05)
    for rep in range(3):
        conns, times, lock = [], [], threading.Lock()
        def opener(k):
            for _ in range(k):
                t = time.time()
                try: s = socket.create_connection(("127.0.0.1", admin), 10)
                except OSError: s = None
                with lock:
                    times.append(time.time() - t)
                    if s: conns.append(s)
        ts = [threading.Thread(target=opener, args=(60,)) for _ in range(20)]
        for t in ts: t.start()
        for t in ts: t.join()
        print(f"  burst1200 #{rep}: slow(>0.9s)={sum(t > 0.9 for t in times)} max={max(times):.3f}", flush=True)
        for s in conns: s.close()
        time.sleep(1)
    for rep in range(3):
        ask(admin, "DEBUG STALL 0 2000"); ask(admin, "DEBUG STALL 1 2000")
        res, order, lock = {}, [], threading.Lock()
        def st(i):
            r, t = ask(admin, "STATUS", 20)
            with lock: res[i] = r[:7]; order.append(i)
        ts = []
        for i in range(30):
            t = threading.Thread(target=st, args=(i,)); t.start(); ts.append(t); time.sleep(0.001)
        for t in ts: t.join()
        ans = [i for i in order if res[i] != "NO busy"]
        print(f"  status #{rep}: answered={len(ans)} busy={30-len(ans)} order={ans}", flush=True)
        time.sleep(2.5)
    p.terminate(); p.wait()

work = tempfile.mkdtemp(dir="/tmp/duet807/probe_run")
auth = witness_state.Authority(BUILD, work)
try:
    for e in sys.argv[2:]:
        print("==", e, flush=True); run(e, work, auth)
finally:
    auth.stop()
