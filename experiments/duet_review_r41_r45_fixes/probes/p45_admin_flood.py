"""Duet probe p45: can an unauthenticated flood of the TLS admin port's handshake
pool (tls::Acceptor, kMaxPending 4) make the witnesses fail over a healthy primary?

Setup = test_port_auth_admin B1 up to READY (3 TLS witnesses, --failover-ms 600,
--poll-ms 100, TLS pair node-a primary / node-b standby). Then, for SECONDS, flood
node-a's admin port and watch node-b's HEALTH (term/role) and an operator's HEALTH
latency to node-a.

  p45_admin_flood.py BUILD MODE SECONDS
  MODE: none (control) | idle1 (silent TCP from 127.0.0.1 only) |
        idleN (silent TCP from 127.0.0.2..9) | helloN (a real ClientHello, then
        silence, from 127.0.0.2..9)
"""
import os, socket, ssl, sys, tempfile, shutil, threading, time
sys.path.insert(0, os.environ["SNC_TESTS"])
import test_listen_exposure as lx
import test_port_auth as pa
import test_port_auth_admin as t

MODE, SECONDS = sys.argv[2], float(sys.argv[3])


def client_hello():
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.check_hostname = False
    ctx.verify_mode = ssl.CERT_NONE
    ctx.set_alpn_protocols([t.ADMIN])
    i, o = ssl.MemoryBIO(), ssl.MemoryBIO()
    s = ctx.wrap_bio(i, o)
    try:
        s.do_handshake()
    except ssl.SSLWantReadError:
        pass
    return o.read()


def flood(port, srcs, hello, stop, stats):
    socks = []
    while not stop.is_set():
        for src in srcs:
            try:
                s = socket.socket()
                s.bind((src, 0))
                s.setblocking(False)
                try:
                    s.connect(("127.0.0.1", port))
                except BlockingIOError:
                    pass
                if hello:
                    time.sleep(0.001)
                    try:
                        s.send(hello)
                    except OSError:
                        pass
                socks.append(s)
                stats["conns"] += 1
            except OSError:
                stats["err"] += 1
        if len(socks) > 800:
            for s in socks[:400]:
                s.close()
            del socks[:400]
        time.sleep(0.002)
    for s in socks:
        s.close()


def watchers(pr, work, ca, wp, watch):
    fo = int(os.environ.get("FAILOVER_MS", "1000"))
    peers = ",".join(f"w{i + 1}@127.0.0.1:{p}" for i, p in enumerate(wp))
    for i, p in enumerate(wp):
        n = f"w{i + 1}"
        d = ca.issue("member", n)
        pr.start(n, [t.WITNESS, "--port", p, "--state", f"{work}/{n}.state", "--new-state", 1, "--id", i,
                     "--peers", peers, "--failover-ms", fo, "--poll-ms", 100, *watch] + pa.tls_args(d))
    for p in wp:
        lx.wait(lambda p=p: p in lx.listening(), f"witness {p}")
    return peers


def main():
    work = tempfile.mkdtemp(prefix="p45-")
    pr = lx.Procs(work)
    ca = pa.CA(work)
    try:
        p = lx.free_ports(9, span=2)
        wp, (adm_a, adm_b, repl_a, repl_b, seed_a, seed_b) = p[:3], p[3:]
        peers = watchers(pr, work, ca, wp, ["--primary", f"node-a@127.0.0.1:{adm_a}",
                                              "--standby", f"node-b@127.0.0.1:{adm_b}"])
        op = ca.issue("operator", "op")
        auth = pa.authority(peers, op)
        common = ["--shards", 1, "--objects", 1000, "--space-uuid", t.UUID, "--witness", peers,
                  "--lease-authority", auth, "--replica-timeout-ms", 500]
        pr.start("b", [t.SERVER, "--data-dir", f"{work}/b", "--admin-port", adm_b, "--standby", repl_b,
                       "--replica-of", f"node-a@127.0.0.1:{repl_a}", "--seed-port", seed_b, *common]
                 + pa.tls_args(ca.issue("member", "node-b")))
        lx.wait(lambda: adm_b in lx.listening(), "node-b admin port")
        pr.start("a", [t.SERVER, "--data-dir", f"{work}/a", "--admin-port", adm_a, "--replica-of",
                       f"node-b@127.0.0.1:{repl_b}", "--seed-port", seed_a, *common]
                 + pa.tls_args(ca.issue("member", "node-a")))
        lx.wait(lambda: t.fields(t.admin(adm_a, "HEALTH", op)).get("role") == "p", "node-a primary")
        lx.wait(lambda: (pa.tls_ask(wp[0], "READ ha/0", op) or "").split()[4:5] == ["0"], "group READY", 30)
        time.sleep(2)
        srcs = {"none": [], "idle1": ["127.0.0.1"]}.get(MODE, [f"127.0.0.{i}" for i in range(2, 10)])
        hello = client_hello() if MODE.startswith("hello") else b""
        stop, stats = threading.Event(), {"conns": 0, "err": 0}
        ths = [threading.Thread(target=flood, args=(adm_a, srcs, hello, stop, stats)) for _ in range(4 if srcs else 0)]
        for th in ths:
            th.start()
        ok = miss = 0
        lat = []
        t0 = time.time()
        term_b = role_b = None
        while time.time() - t0 < SECONDS:
            s = time.time()
            r = t.admin(adm_a, "HEALTH", op)
            if r:
                ok += 1
                lat.append(time.time() - s)
            else:
                miss += 1
            time.sleep(0.05)
        stop.set()
        for th in ths:
            th.join()
        time.sleep(3)
        hb = t.fields(t.admin(adm_b, "HEALTH", op))
        ha = t.fields(t.admin(adm_a, "HEALTH", op))
        lat.sort()
        p50 = lat[len(lat) // 2] if lat else None
        print(f"p45 failover_ms={os.environ.get('FAILOVER_MS', '1000')} mode={MODE} seconds={SECONDS} flood_conns={stats['conns']} flood_err={stats['err']} "
              f"op_health ok={ok} miss={miss} p50_s={p50 and round(p50, 4)} max_s={lat and round(lat[-1], 4)} | "
              f"after: node-a role={ha.get('role')} term={ha.get('term')}; node-b role={hb.get('role')} term={hb.get('term')} "
              f"=> {'FALSE FAILOVER' if hb.get('term', '0') != '0' else 'no failover'}")
        for name in ("w1", "w2", "w3"):
            lines = [l for l in pr.log(name).splitlines() if "PROMOTE" in l or "fail" in l.lower()]
            if lines:
                print(f"  {name}: " + " | ".join(lines[-3:]))
    finally:
        pr.stop()
        shutil.rmtree(work, ignore_errors=True)


main()
