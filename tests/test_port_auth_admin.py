"""Port authentication, slice S2 (docs/PORT_AUTHENTICATION_DESIGN.md 5.7, 13):
mutual TLS on the admin port and every dial to it.

  B1 failover   three TLS witnesses watch a TLS pair over the admin port:
                HEALTH (with cert_days) and STATUS answer an operator; plain
                TCP, a self-signed certificate, another CA, another cluster,
                an expired certificate, two URI names, no ALPN, a wrong ALPN
                and a client certificate get no byte, PROMOTE and MOVE EXPORT
                from a client included; only admin, replication and seed
                ports listen. SIGKILL the primary: the witnesses promote the
                standby (term 1), and the old primary, restarted with its own
                command line, rejoins as its standby
  B2 dialers    a witness watching, and a node rejoining, an admin port that
                answers with an operator, client, other-cluster or wrongly
                named certificate send it nothing; the control (node-b) gets
                its HEALTH
  B3 move       snc_ctl move on a two-group --control cluster in TLS mode:
                the slot moves (DONE)
  B4 driver     snc_ctl move whose map names node 1's admin port, answered
                by a member named node-9, sends it nothing; node 2's, answered
                by node-2, gets MOVE ROLE
  B5 admission  plaintext admin port, descriptor limit 450: 256 silent
                connections fill the half-read set, then 256 more queue
                behind DEBUG ACCEPT-HOLD and are accepted in one pass; each
                is admitted as it is accepted (the oldest evicted past 256),
                so no accept fails (staged first, 512 sockets would pass the
                limit) and HEALTH answers
  B6 flood      silent TCP from 127.0.0.2-9 floods the primary's TLS admin
                port: the witnesses' address keeps its handshake slots, so
                HEALTH from it keeps answering, the term stays 0 and no
                witness fails over (Duet F1). Control: SIGKILL the primary
                with both admin ports flooded: node-b is promoted to term 1
                and node-a rejoins as its standby"""
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_listen_exposure as lx  # noqa: E402
import test_port_auth as pa  # noqa: E402

SERVER, WITNESS, CTL = pa.SERVER, pa.WITNESS, pa.CTL
ADMIN = "snc-admin/1"
UUID = "5a" * 16


def admin(port, line, d, alpn=ADMIN, src=None):
    try:
        return pa.tls_ask(port, line, d, alpn=alpn, src=src)
    except OSError:
        return None


def fields(reply):
    return dict(kv.split("=", 1) for kv in (reply or "").split() if "=" in kv)


def watchers(pr, work, ca, wp, watch, extra=()):
    """Three TLS witnesses; watch is the list of --primary/--group arguments."""
    peers = ",".join(f"w{i + 1}@127.0.0.1:{p}" for i, p in enumerate(wp))
    for i, p in enumerate(wp):
        n = f"w{i + 1}"
        d = f"{ca.dir}/{n}" if os.path.exists(f"{ca.dir}/{n}") else ca.issue("member", n)
        pr.start(n, [WITNESS, "--port", p, "--state", f"{work}/{n}.state", "--new-state", 1, "--id", i,
                     "--peers", peers, "--failover-ms", 600, "--poll-ms", 100, *watch, *extra] + pa.tls_args(d))
    for p in wp:
        lx.wait(lambda p=p: p in lx.listening(), f"witness {p}")
    return peers


def pair(pr, work, ca, client=False):
    """B1's cluster up to READY: three witnesses, node-a primary, node-b standby;
    with client, client ports ports[0] and ports[1]."""
    p = lx.free_ports(11, span=2)
    wp, (adm_a, adm_b, repl_a, repl_b, seed_a, seed_b), ports = p[:3], p[3:9], p[9:] if client else None
    peers = watchers(pr, work, ca, wp, ["--primary", f"node-a@127.0.0.1:{adm_a}",
                                        "--standby", f"node-b@127.0.0.1:{adm_b}"])
    op = ca.issue("operator", "op")
    auth = pa.authority(peers, op)
    common = ["--shards", 1, "--objects", 1000, "--witness", peers,
              "--lease-authority", auth, "--replica-timeout-ms", 500]
    a = [SERVER, "--data-dir", f"{work}/a", "--admin-port", adm_a, "--replica-of", f"node-b@127.0.0.1:{repl_b}",
         "--seed-port", seed_a, "--rejoin", f"{repl_a},node-b@127.0.0.1:{adm_b},node-b@127.0.0.1:{seed_b}",
         *common, *(["--port", ports[0]] if ports else [])] + pa.tls_args(ca.issue("member", "node-a"))
    # node-a founds the space (its first start, without --rejoin); node-b joins with its UUID (N1).
    i = a.index("--rejoin")
    pr.start("a", a[:i] + a[i + 2:])
    lx.wait(lambda: fields(admin(adm_a, "HEALTH", op)).get("role") == "p", "node-a primary over TLS admin")
    uuid = fields(admin(adm_a, "HEALTH", op))["uuid"]
    pr.start("b", [SERVER, "--data-dir", f"{work}/b", "--admin-port", adm_b, "--standby", repl_b, "--space-uuid", uuid,
                   "--replica-of", f"node-a@127.0.0.1:{repl_a}", "--seed-port", seed_b, *common,
                   *(["--port", ports[1]] if ports else [])] + pa.tls_args(ca.issue("member", "node-b")))
    lx.wait(lambda: adm_b in lx.listening(), "node-b admin port")
    lx.wait(lambda: (pa.tls_ask(wp[0], "READ ha/0", op) or "").split()[4:5] == ["0"], "group READY", 30)
    return wp, adm_a, adm_b, repl_b, seed_a, seed_b, op, a, ports


def b1_failover(work):
    pr = lx.Procs(work)
    ca = pa.CA(work)
    try:
        wp, adm_a, adm_b, repl_b, seed_a, seed_b, op, a, _ = pair(pr, work, ca)
        h = fields(admin(adm_a, "HEALTH", op))
        assert h["term"] == "0" and h["cert_days"].startswith("36"), h
        assert fields(admin(adm_b, "STATUS", op)).get("role") == "s"
        assert fields(admin(adm_b, "HEALTH", f"{ca.dir}/w1")).get("role") == "s", "a member is refused"
        nodes = [p for p in pr.ps if p.args[0] == SERVER]
        ports = set().union(*(pa.owned_listeners(p.pid) for p in nodes))
        assert ports == {adm_a, adm_b, repl_b, seed_a, seed_b}, f"unexpected listeners {sorted(ports)}"
        bad = refusals(work, ca)
        for what, d in bad.items():
            assert admin(adm_b, "HEALTH", d) is None, f"{what} was answered"
        client = bad["client role"]
        assert admin(adm_b, "PROMOTE", client) is None and admin(adm_a, "MOVE EXPORT 0 0", client) is None
        assert admin(adm_b, "HEALTH", op, alpn=None) is None, "no ALPN was answered"
        assert admin(adm_b, "HEALTH", op, alpn="snc-witness/1") is None, "wrong ALPN was answered"
        assert pa.plain_ask(adm_b, "PROMOTE") == b"", "plain TCP got bytes"
        assert fields(admin(adm_b, "HEALTH", op)).get("role") == "s", "the standby moved"
        # Failover by TLS PROMOTE, and the old primary back as standby.
        nodes[0].send_signal(signal.SIGKILL)
        nodes[0].wait()
        h = lx.wait(lambda: (lambda f: f if f.get("role") in ("p", "n") else None)(fields(admin(adm_b, "HEALTH", op))),
                    "node-b promoted", 30)
        assert h["term"] == "1", h
        pr.start("a2", a)
        lx.wait(lambda: "rejoin: " in pr.log("a2"), "node-a's rejoin decision")
        assert "starting as its standby" in pr.log("a2"), pr.log("a2")
        lx.wait(lambda: fields(admin(adm_a, "HEALTH", op)).get("role") == "s", "node-a standby", 30)
        lx.wait(lambda: "replication link from node-b" in pr.log("a2"), "node-a linked from node-b", 30)
        for p in pr.ps:
            if p.args[0] == SERVER and p.poll() is None:
                p.send_signal(signal.SIGTERM)
                assert p.wait(timeout=20) == 0, p.args
        print(f"  B1: HEALTH cert_days={h.get('cert_days')} and STATUS over TLS admin; {len(bad) + 5} refusals; "
              "failover by TLS PROMOTE to term 1; old primary rejoined as standby, linked from node-b")
    finally:
        pr.stop()


def refusals(work, ca):
    other = pa.CA(work, sub="other")
    other_cluster = pa.CA(work, cluster="lab2", sub="lab2")
    shutil.copy(f"{ca.dir}/ca.key", f"{other_cluster.dir}/ca.key")
    shutil.copy(f"{ca.dir}/ca.pem", f"{other_cluster.dir}/ca.pem")
    now = time.time()
    ss = os.path.join(work, "self")
    os.makedirs(ss)
    pa.sh("openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-subj",
          "/CN=self", "-addext", "subjectAltName=URI:snc://lab/operator/self", "-keyout", f"{ss}/key.pem",
          "-out", f"{ss}/cert.pem", "-days", "30")
    return {
        "no certificate": None,
        "self-signed": ss,
        "other CA": other.issue("operator", "op"),
        "other cluster": other_cluster.issue("operator", "op"),
        "expired": ca.sign("old", "URI:snc://lab/operator/old", pa.stamp(now - 7200), pa.stamp(now - 3600)),
        "two URIs": ca.sign("two", "URI:snc://lab/operator/a,URI:snc://lab/operator/b"),
        "client role": ca.issue("client", "app"),
    }


def b2_dialers(work):
    ca = pa.CA(work)
    other_cluster = pa.CA(work, cluster="lab2", sub="lab2")
    shutil.copy(f"{ca.dir}/ca.key", f"{other_cluster.dir}/ca.key")
    shutil.copy(f"{ca.dir}/ca.pem", f"{other_cluster.dir}/ca.pem")
    real = pa.CA(work, sub="real")
    shutil.copy(f"{ca.dir}/ca.key", f"{real.dir}/ca.key")
    shutil.copy(f"{ca.dir}/ca.pem", f"{real.dir}/ca.pem")
    cases = [("operator", ca.issue("operator", "node-b")),
             ("client", ca.issue("client", "app")),
             ("other cluster", other_cluster.issue("member", "node-b")),
             ("wrong name", ca.issue("member", "node-c")),
             ("control: node-b", real.issue("member", "node-b"))]
    node_a = ca.issue("member", "node-a")
    for what, d in cases:
        pr = lx.Procs(work)
        try:
            w, adm_a, adm_b, x = lx.free_ports(4)
            fake = pa.FakeServer(adm_b, d, ADMIN)
            pr.start("w", [WITNESS, "--port", w, "--state", f"{work}/w.state", "--new-state", 1, "--poll-ms", 100,
                           "--primary", f"node-a@127.0.0.1:{adm_a}", "--standby", f"node-b@127.0.0.1:{adm_b}"]
                     + pa.tls_args(f"{ca.dir}/w" if os.path.exists(f"{ca.dir}/w") else ca.issue("member", "w")))
            shutil.rmtree(f"{work}/a", ignore_errors=True)
            pr.start("a", [SERVER, "--shards", 1, "--objects", 1000, "--data-dir", f"{work}/a", "--space-uuid", UUID,
                           "--rejoin", f"{x},node-b@127.0.0.1:{adm_b},node-b@127.0.0.1:{x + 1}",
                           "--leases", "nl@127.0.0.1:1", "--lease-authority", 1]  # never reached: only the rejoin is watched
                     + pa.tls_args(node_a))
            lx.wait(lambda: "rejoin: " in pr.log("a"), "rejoin decision")
            time.sleep(1)
            fake.close()
            if what.startswith("control"):
                assert b"HEALTH" in fake.got, "the control got no HEALTH: the test proves nothing"
            else:
                assert fake.got == b"", f"{what}: {fake.got[:60]!r} sent"
                assert "unreachable" in pr.log("a"), pr.log("a")
                assert "TLS refused" in pr.log("w") and "TLS refused" in pr.log("a"), pr.log("w") + pr.log("a")
        finally:
            pr.stop()
            try:
                os.remove(f"{work}/w.state")
            except FileNotFoundError:
                pass
    print(f"  B2: the watcher and a rejoining node sent nothing to {len(cases) - 1} wrong admin ports; "
          "the control got HEALTH")


def b3_move(work):
    pr = lx.Procs(work)
    ca = pa.CA(work)
    try:
        p = lx.free_ports(3 + 4 * 4, span=2)
        wp, nodes = p[:3], [p[3 + 4 * i: 3 + 4 * (i + 1)] for i in range(4)]
        adm = {i + 1: nodes[i][0] for i in range(4)}
        link = {i + 1: nodes[i][1] for i in range(4)}
        cli = {i + 1: nodes[i][2] for i in range(4)}
        repl = {i + 1: nodes[i][3] for i in range(4)}
        groups = ",".join(f"2:{2 * g + 1}/{link[2 * g + 1]}/{cli[2 * g + 1]}+{2 * g + 2}/{link[2 * g + 2]}/"
                          f"{cli[2 * g + 2]}" for g in range(2))
        watch = []
        for g in range(2):
            watch += ["--group", f"{g}=node-{2 * g + 1}@127.0.0.1:{adm[2 * g + 1]},"
                                 f"node-{2 * g + 2}@127.0.0.1:{adm[2 * g + 2]}"]
        control = watchers(pr, work, ca, wp, watch)
        op = ca.issue("operator", "op")
        r = subprocess.run([CTL, "--control", control, *pa.tls_args(op), "init", "--nodes",
                            ",".join(f"{i}@127.0.0.1:{adm[i]}" for i in range(1, 5)), "--groups", groups],
                           capture_output=True, text=True)
        assert r.returncode == 0, r.stdout + r.stderr
        auth = pa.authority(control, op)

        def start(i):
            peer = i - 1 if i % 2 == 0 else i + 1
            args = [SERVER, "--shards", 2, "--objects", 10000, "--data-dir", f"{work}/n{i}", "--control", control,
                    "--node-id", i, "--admin-port", adm[i], "--witness", control, "--lease-authority", auth,
                    "--replica-of", f"node-{peer}@127.0.0.1:{repl[peer]}", "--replica-timeout-ms", 300]
            if i % 2 == 0:
                args += ["--standby", repl[i]]
            pr.start(f"n{i}", args + pa.tls_args(ca.issue("member", f"node-{i}")))

        for i in (2, 4):
            start(i)
        for i in (2, 4):
            lx.wait(lambda i=i: adm[i] in lx.listening(), f"node {i} admin")
        for i in (1, 3):
            start(i)
        for i, role in ((1, "p"), (2, "s"), (3, "p"), (4, "s")):
            lx.wait(lambda i=i, role=role: fields(admin(adm[i], "HEALTH", op)).get("role") == role, f"node {i} {role}",
                    30)
        r = subprocess.run([CTL, "--control", control, *pa.tls_args(op), "move", "0", "1"], capture_output=True,
                           text=True, timeout=120)
        assert r.returncode == 0 and r.stdout.startswith("DONE"), r.stdout + r.stderr
        m = pa.tls_ask(wp[0], "PLACEMENT GET", op)
        print(f"  B3: snc_ctl move 0 1 over TLS admin: {r.stdout.strip()[:60]}; map {m.split()[0] if m else None}")
    finally:
        pr.stop()


def b4_driver(work):
    pr = lx.Procs(work)
    ca = pa.CA(work)
    fakes = []
    try:
        p = lx.free_ports(3 + 4, span=2)
        wp, adm = p[:3], p[3:]
        control = watchers(pr, work, ca, wp, [])
        op = ca.issue("operator", "op")
        groups = ",".join(f"1:{2 * g + 1}/{adm[2 * g] + 1}/0+{2 * g + 2}/{adm[2 * g + 1] + 1}/0" for g in range(2))
        r = subprocess.run([CTL, "--control", control, *pa.tls_args(op), "init", "--nodes",
                            ",".join(f"{i + 1}@127.0.0.1:{adm[i]}" for i in range(4)), "--groups", groups],
                           capture_output=True, text=True)
        assert r.returncode == 0, r.stdout + r.stderr
        wrong = pa.FakeServer(adm[0], ca.issue("member", "node-9"), ADMIN)
        right = pa.FakeServer(adm[1], ca.issue("member", "node-2"), ADMIN)
        fakes = [wrong, right]
        drv = subprocess.Popen([CTL, "--control", control, *pa.tls_args(op), "move", "0", "1"],
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        lx.wait(lambda: b"MOVE ROLE" in right.got, "the driver asks node-2", 30)
        drv.kill()
        out = drv.communicate()[0]
        assert wrong.got == b"", f"node-9 answering node 1 got {wrong.got[:60]!r}"
        assert "TLS refused" in out, out
        print("  B4: the driver sent nothing to node 1's admin port answered by node-9; node-2 got MOVE ROLE")
    finally:
        for f in fakes:
            f.close()
        pr.stop()


def sockets(pid):
    n = 0
    for fd in os.listdir(f"/proc/{pid}/fd"):
        try:
            n += os.readlink(f"/proc/{pid}/fd/{fd}").startswith("socket:")
        except OSError:
            pass
    return n


def b5_admission(work):
    import resource
    import socket
    import threading
    pr = lx.Procs(work)
    held = []
    try:
        a, w = lx.free_ports(2)
        pr.start("w1", lx.witness_state.lease_authority(lx.BUILD, w, f"{work}/w1.state"))
        lease = ["--leases", f"127.0.0.1:{w}", "--lease-authority", lx.witness_state.authority_id(lx.BUILD, w)]
        limit = lambda: resource.setrlimit(resource.RLIMIT_NOFILE, (450, 450))  # noqa: E731
        log = open(f"{work}/n.log", "w")
        p = subprocess.Popen([SERVER, "--shards", "1", "--objects", "1000", "--data-dir", f"{work}/n", "--admin-port",
                              str(a), "--debug-admin", *lease], stdout=log, stderr=subprocess.STDOUT,
                             preexec_fn=limit)
        pr.ps.append(p)
        lx.wait(lambda: a in lx.listening(), "admin port")
        before = sockets(p.pid)

        def silent(n):
            for _ in range(n):
                c = socket.socket()
                c.settimeout(10)
                c.connect(("127.0.0.1", a))
                held.append(c)

        # 256 silent connections fill the half-read set (each has kReadMs,
        # 500 ms, to send its line); then accepts stop for 300 ms while 256
        # more queue, all accepted in the pass that ends the hold.
        t0 = time.time()
        silent(256)
        assert pa.plain_ask(a, "DEBUG ACCEPT-HOLD 300").strip() == b"OK"
        silent(256)
        queued = time.time() - t0
        peak = 0
        end = time.time() + 1
        while time.time() < end:
            peak = max(peak, sockets(p.pid))
            time.sleep(0.002)
        h = fields(pa.plain_ask(a, "HEALTH").decode())
        assert queued < 0.3, f"queueing took {queued:.2f} s: the first 256 may have timed out, the test proves nothing"
        assert h.get("role") and h["adm_accept_fail"] == "0", h
        assert int(h["adm_evicted"]) >= 200 and h["adm_half_hw"] == "256", h
        print(f"  B5: 256 silent connections, then 256 accepted in one pass: accept_fail 0, evicted "
              f"{h['adm_evicted']}, peak sampled {peak - before} admin sockets, HEALTH answered")
    finally:
        for c in held:
            c.close()
        pr.stop()


def flood(ports, seconds):
    """Silent TCP connections to ports from 127.0.0.2-9 (Duet's p45), as fast as they go."""
    import socket
    import threading
    end = time.time() + seconds

    def run():
        held = []
        while time.time() < end:
            for src in range(2, 10):
                for port in ports:
                    s = socket.socket()
                    s.bind((f"127.0.0.{src}", 0))
                    s.setblocking(False)
                    try:
                        s.connect(("127.0.0.1", port))
                    except OSError:
                        pass
                    held.append(s)
            if len(held) > 800:
                for s in held[:400]:
                    s.close()
                del held[:400]
            time.sleep(0.002)
        for s in held:
            s.close()

    ths = [threading.Thread(target=run) for _ in range(4)]
    for t in ths:
        t.start()
    for t in ths:
        t.join()


def flooding(ports, seconds):
    return subprocess.Popen([sys.executable, os.path.abspath(__file__), lx.BUILD, "flood", ",".join(map(str, ports)),
                             str(seconds)])


def b6_flood(work):
    pr = lx.Procs(work)
    ca = pa.CA(work)
    fl = []
    try:
        wp, adm_a, adm_b, repl_b, seed_a, seed_b, op, a, _ = pair(pr, work, ca)
        fl.append(flooding([adm_a], 8))
        time.sleep(1)
        ok, gap, last = 0, 0.0, time.time()
        end = time.time() + 6
        while time.time() < end:
            if fields(admin(adm_a, "HEALTH", op)).get("role") == "p":
                ok += 1
                gap, last = max(gap, time.time() - last), time.time()
            time.sleep(0.05)
        far = sum(fields(admin(adm_a, "HEALTH", op, src="127.0.0.10")).get("role") == "p" for _ in range(20))
        ha, hb = fields(admin(adm_a, "HEALTH", op)), fields(admin(adm_b, "HEALTH", op))
        assert (ha.get("role"), ha.get("term"), hb.get("role"), hb.get("term")) == ("p", "0", "s", "0"), (ha, hb)
        assert ok >= 40 and gap < 0.6, f"HEALTH from a known address: {ok} answers, longest gap {gap:.2f} s"
        assert not any("failover" in pr.log(f"w{i}") for i in (1, 2, 3)), "a witness failed over"
        # Control: the primary really lost while both admin ports are flooded.
        fl.append(flooding([adm_a, adm_b], 30))
        node_a = next(p for p in pr.ps if p.args[:3] == a[:3] and p.poll() is None)
        node_a.send_signal(signal.SIGKILL)
        node_a.wait()
        t0 = time.time()
        h = lx.wait(lambda: (lambda f: f if f.get("role") in ("p", "n") else None)(fields(admin(adm_b, "HEALTH", op))),
                    "node-b promoted under flood", 20)
        took = time.time() - t0
        assert h["term"] == "1", h
        pr.start("a2", a)
        lx.wait(lambda: fields(admin(adm_a, "HEALTH", op)).get("role") == "s", "node-a standby under flood", 30)
        lx.wait(lambda: "replication link from node-b" in pr.log("a2"), "node-a linked from node-b", 30)
        print(f"  B6: silent flood from 127.0.0.2-9 on the primary's admin port: term 0, no failover, {ok} HEALTH "
              f"answers in 6 s from a witness's address (longest gap {gap:.2f} s), {far}/20 from 127.0.0.10; "
              f"primary SIGKILLed under flood: node-b term 1 seen {took:.1f} s later, node-a rejoined as standby")
    finally:
        for f in fl:
            f.kill()
            f.wait()
        pr.stop()


CASES = {"b1": b1_failover, "b2": b2_dialers, "b3": b3_move, "b4": b4_driver, "b5": b5_admission, "b6": b6_flood}


def main():
    if sys.argv[2:3] == ["flood"]:
        return flood([int(p) for p in sys.argv[3].split(",")], float(sys.argv[4]))
    pick = sys.argv[2:] or list(CASES)
    for name in pick:
        work = tempfile.mkdtemp(prefix=f"snc-pa2-{name}-")
        try:
            CASES[name](work)
        finally:
            if os.environ.get("SNC_KEEP"):
                print(f"kept {work}")
            else:
                shutil.rmtree(work, ignore_errors=True)
    print("test_port_auth_admin: ok")


if __name__ == "__main__":
    main()
