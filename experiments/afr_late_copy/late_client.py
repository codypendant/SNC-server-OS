#!/usr/bin/env python3
"""python3 late_client.py <checkout with build/> [late|control ...]: AFR-R-62 with the project's own net::Client, a pair that
stays healthy apart from its standby links, and a caller that makes one deposit at a time.
late     a relay between client and node holds back the connections it has; the client times out, connects again and
         is refused for load; the load passes; the relay delivers what it held
control  the same, but the relay never delivers it"""
import os, socket, struct, subprocess, sys, tempfile, threading, time
B = os.path.abspath(sys.argv[1])
names = sys.argv[2:] or ["late", "control"]
sys.argv = ["x", B + "/build", "none"]
sys.path.insert(0, B + "/tests")
import test_fail_closed as fc, test_health as th, test_two_copy as tc


class Relay:
    """Like a slow path: hold() keeps back what clients send on the connections open then; deliver() lets it through."""
    def __init__(self, at, to):
        self.to, self.epoch, self.held, self.go = to, 0, [], threading.Event()
        getattr(sys.modules.get("sitecustomize"), "proxy", lambda *a: None)(at, to)
        self.l = socket.create_server(("127.0.0.1", at))
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            c, _ = self.l.accept()
            u = socket.create_connection(("127.0.0.1", self.to), 5)
            u.settimeout(None)
            for a, b, up in ((c, u, True), (u, c, False)):
                threading.Thread(target=self.pump, args=(a, b, up, self.epoch), daemon=True).start()

    def pump(self, a, b, up, epoch):
        try:
            while d := a.recv(65536):
                if epoch != self.epoch and up:
                    self.held.append(len(d))
                    self.go.wait()
                b.sendall(d)
            if up and epoch != self.epoch:
                self.go.wait()
            b.shutdown(socket.SHUT_WR)
        except OSError:
            pass

    def hold(self):
        self.epoch += 1


def build_client():
    out = tempfile.mkdtemp(prefix="snc-client-") + "/net_bench"  # the name tls_suite.sh knows a client by
    subprocess.run(["g++", "-std=c++20", "-O1", "-I" + B + "/include", "-o", out, __file__.rsplit("/", 1)[0] + "/late_client.cpp",
                    B + "/build/libsnc_core.a", B + "/build/libsnc_tls.a", "/opt/openssl-3.5.10/lib/libssl.a",
                    "/opt/openssl-3.5.10/lib/libcrypto.a", "-luring", "-lxxhash", "-lmimalloc", "-lpthread", "-ldl"], check=True)
    return out


def emits(pr):
    return int(th.fields(th.ask(pr.adm[0], "GAUGES 0", 3)[0])["s0.emits_now"])


def run(name):
    pr = th.Pair(proxied=True)
    try:
        a = pr.cli[0]
        oid = fc.create_here(a)
        relays = [Relay(pr.b + 2 + i, a + i) for i in range(2)]
        c = subprocess.Popen([CLIENT, str(pr.b + 2), oid, str(fc.OP_DEPOSIT), "3000"], stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, text=True, bufsize=1)
        c.stdin.write("d\n")
        assert c.stdout.readline().startswith("answered 0")
        for r in relays: r.hold()
        c.stdin.write("d\n")  # held back; the client gives up after 5 s
        time.sleep(1)
        tc.cut_with_backlog(pr, pr.proxies[3:5])
        said = c.stdout.readline().strip()
        n = emits(pr)
        for p in pr.proxies[3:5]:
            p.heal()
        fc.wait(lambda: emits(pr) < 1024, "drained", 60)
        t0 = time.time()
        if name == "late":
            for r in relays: r.go.set()
        end = c.stdout.readline().strip()
        c.stdin.close(); c.wait(10)
        time.sleep(.5)
        print(f"== {name}: {n} follow-ups; {said}; {end}; bytes held back {[sum(r.held) for r in relays]}; "
              f"2 deposits made, in the balance: {fc.balance(a, oid)[1] - tc.START}", flush=True)
    finally:
        pr.stop()


CLIENT = build_client()
for x in names:
    run(x)
