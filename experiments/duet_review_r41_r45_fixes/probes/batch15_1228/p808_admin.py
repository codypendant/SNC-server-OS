"""Duet probe (PR 808): the admin queue on both engines. usage: p808_admin.py BUILD ENGINE_BINARY..."""
import os, re, socket, subprocess, sys, tempfile, threading, time
BUILD = sys.argv[1]
sys.path.insert(0, "/tmp/duet807/w808/tests")
import witness_state, ports

def ask(port, line, timeout=10, rcvbuf=None, read=True):
    t = time.time()
    c = socket.socket()
    if rcvbuf: c.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, rcvbuf)
    c.settimeout(timeout)
    try:
        c.connect(("127.0.0.1", port)); ct = time.time() - t
        c.sendall(line.encode() + b"\n")
        if not read: return c, ct
        buf = b""
        while not buf.endswith(b"\n"):
            r = c.recv(65536)
            if not r: break
            buf += r
        c.close()
        return buf.decode(errors="replace").rstrip("\n"), time.time() - t
    except OSError as e:
        c.close(); return f"<{type(e).__name__}>", time.time() - t

def health(admin):
    h, _ = ask(admin, "HEALTH")
    return dict(re.findall(r"(adm_\w+)=(\d+)", h))

def run(engine, work, auth):
    port, admin = ports.free_ports(2)
    log = open(f"{work}/{os.path.basename(engine)}.log", "w")
    p = subprocess.Popen([engine, "--shards", "2", "--port", str(port), "--admin-port", str(admin), "--debug-admin",
                          *auth.args], stdout=log, stderr=log)
    end = time.time() + 20
    while time.time() < end and not ask(admin, "HEALTH", 1)[0].startswith("role="): time.sleep(0.05)
    out = {}
    # 1. Bursts of silent connections: connect times, HEALTH after, evictions.
    for n in (300, 600, 1200):
        before = int(health(admin).get("adm_evicted", 0))
        conns, times, lock = [], [], threading.Lock()
        def opener(k):
            for _ in range(k):
                t = time.time()
                try:
                    s = socket.create_connection(("127.0.0.1", admin), 10)
                except OSError:
                    s = None
                with lock:
                    times.append(time.time() - t)
                    if s: conns.append(s)
        ts = [threading.Thread(target=opener, args=(n // 20,)) for _ in range(20)]
        for t in ts: t.start()
        for t in ts: t.join()
        h, ht = ask(admin, "HEALTH")
        after = int(re.search(r"adm_evicted=(\d+)", h)[1]) if "adm_evicted" in h else -1
        times.sort()
        out[f"burst{n}"] = dict(opened=len(conns), connect_max_s=round(times[-1], 3), connect_p99_s=round(times[int(len(times) * .99) - 1], 3),
                                over_0_9s=sum(t > 0.9 for t in times), health_s=round(ht, 3), evicted=after - before)
        for s in conns: s.close()
        time.sleep(0.8)
    # 2. Queue bound while shard 0 is stalled: 30 STATUS sent 20 ms apart; order of answers.
    assert ask(admin, "DEBUG STALL 0 3000")[0] == "OK"
    assert ask(admin, "DEBUG STALL 1 3000")[0] == "OK"
    res, order, lock = {}, [], threading.Lock()
    def st(i):
        r, t = ask(admin, "STATUS", 20)
        with lock:
            res[i] = (r.split(" ")[0] if not r.startswith("NO") else r, round(t, 2)); order.append(i)
    ts = []
    for i in range(30):
        t = threading.Thread(target=st, args=(i,)); t.start(); ts.append(t); time.sleep(0.02)
    hs = [ask(admin, "HEALTH") for _ in range(3)]
    for t in ts: t.join()
    answered = [i for i in order if not res[i][0].startswith("NO")]
    busy = sorted(i for i in res if res[i][0] == "NO busy")
    out["stalled_status"] = dict(answered=len(answered), busy=len(busy), busy_ids=busy,
                                 answer_order_is_send_order=answered == sorted(answered), answer_order=answered,
                                 health_during_stall_s=[round(h[1], 3) for h in hs], first=res[0])
    time.sleep(3.5)
    # 3. Clients that ask and never read (tiny receive buffer), then HEALTH; counters after the 5 s write deadline.
    big, _ = ask(admin, "GAUGES")
    held = [ask(admin, "GAUGES", rcvbuf=1024, read=False)[0] for _ in range(80)]
    h1 = ask(admin, "HEALTH")
    c1 = health(admin)
    time.sleep(6)
    c2 = health(admin)
    for s in held: s.close()
    out["never_read"] = dict(gauges_bytes=len(big), health_s=round(h1[1], 3),
                             now={k: c1.get(k) for k in ("adm_out", "adm_out_hw", "adm_write_evicted", "adm_write_timeouts")},
                             after6s={k: c2.get(k) for k in ("adm_out", "adm_write_evicted", "adm_write_timeouts", "adm_write_failed")})
    # 4. Half a line held by 300 clients, then a full one.
    halfs = []
    for _ in range(300):
        s = socket.create_connection(("127.0.0.1", admin), 10); s.sendall(b"HEA"); halfs.append(s)
    r = ask(admin, "HEALTH")
    c = health(admin)
    out["half_lines"] = dict(health=r[0][:12], health_s=round(r[1], 3), half=c.get("adm_half"), half_hw=c.get("adm_half_hw"))
    for s in halfs: s.close()
    p.terminate(); p.wait(); log.close()
    return out

if __name__ == "__main__":
    work = tempfile.mkdtemp(dir="/tmp/duet807/probe_run")
    auth = witness_state.Authority(BUILD, work)
    try:
        for e in sys.argv[2:]:
            o = run(e, work, auth)
            print(f"== {os.path.basename(e)}")
            for k, v in o.items(): print(f"  {k}: {v}")
            sys.stdout.flush()
    finally:
        auth.stop()
