#!/usr/bin/env python3
"""Is a transfer credited twice when a node misses a placement epoch? Three real servers and the real move driver.

Account S on A sends 100 to account X on C. S's slot moves A -> B -> A while C is paused, so C misses the epoch
between. What the others send to C passes a forwarder (redirect.c), which delays B's node link: its copy arrives once A's
copy has settled.
  jumped    as above
  stepwise  the same, but C runs and adopts the epoch between
Prints the balances of X and S: right is 1000101 and 999899. Usage: missed_epoch.py BUILD_DIR [ROUNDS]"""
import ctypes
import os
import re
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../../tests"))
BUILD = sys.argv[1]
ROUNDS = int(sys.argv[2]) if len(sys.argv) > 2 else 3
sys.argv = [sys.argv[0], BUILD]
import test_fail_closed as fc  # noqa: E402

xxh = ctypes.CDLL("libxxhash.so.0").XXH3_64bits
xxh.restype, xxh.argtypes = ctypes.c_uint64, [ctypes.c_char_p, ctypes.c_size_t]


class Forward:
    """port + 8 to port. `late`: what group 1 sends waits. `shut`: new connections are closed."""

    def __init__(self, port, is_link):
        self.late = threading.Event()
        self.shut, self.is_link, self.port, self.held = False, is_link, port, 0
        self.l = socket.create_server(("127.0.0.1", port + 8))
        threading.Thread(target=self.run, daemon=True).start()

    def run(self):
        while True:
            try:
                s, _ = self.l.accept()
                if self.shut:
                    s.close()
                    continue
            except OSError:
                return
            try:
                d = socket.create_connection(("127.0.0.1", self.port))
            except OSError:
                s.close()
                continue
            for a, b, fwd in ((s, d, True), (d, s, False)):
                a.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                threading.Thread(target=self.pump, args=(a, b, fwd), daemon=True).start()

    def pump(self, a, b, fwd):
        group = None
        try:
            while data := a.recv(65536):
                if group is None and fwd and self.is_link:
                    group = struct.unpack_from("<H", data, 4)[0]
                if group == 1 and self.late.is_set():
                    self.held += len(data)
                    while self.late.is_set():
                        time.sleep(0.001)
                b.sendall(data)
        except OSError:
            pass
        for s in (a, b):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def run(jump):
    with tempfile.TemporaryDirectory(prefix="snc-s5-") as work:
        procs, fwd = [], []
        try:
            p = fc.free_ports(12, span=2)
            control = ",".join(f"127.0.0.1:{w}" for w in p[:3])
            for i, w in enumerate(p[:3]):
                procs.append(subprocess.Popen(fc.first_start(
                    [f"{BUILD}/snc_witness", "--port", str(w), "--state", f"{work}/w{i}", "--id", str(i),
                     "--peers", control]), stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT))
            time.sleep(0.5)

            admin, lport, client = p[3:6], p[6:9], p[9:12]
            subprocess.run(["cc", "-shared", "-fPIC", "-o", f"{work}/redirect.so", f"{HERE}/redirect.c"], check=True)
            env = {**os.environ, "LD_PRELOAD": f"{work}/redirect.so", "REDIRECT": f"{lport[2]},{admin[2]}"}

            def ctl(*a):
                r = subprocess.run([f"{BUILD}/snc_ctl", "--control", control, "--placement-v2", *map(str, a)],
                                   capture_output=True, text=True, env=env)
                assert r.returncode == 0, r.stdout + r.stderr
                return r.stdout.strip()
            ctl("init", "--nodes", ",".join(f"{n + 1}@127.0.0.1:{admin[n]}" for n in range(3)),
                "--groups", ",".join(f"1:{n + 1}/{lport[n]}/{client[n]}" for n in range(3)))
            fwd = [Forward(lport[2], True), Forward(admin[2], False)]
            srv = []
            for n in range(3):
                srv.append(subprocess.Popen(
                    [f"{BUILD}/snc_server", "--shards", "1", "--objects", "1000", "--data-dir", f"{work}/n{n}",
                     "--control", control, "--node-id", str(n + 1), "--admin-port", str(admin[n]),
                     "--lease-authority", ctl("lease-authority")],
                    stdout=open(f"{work}/n{n}.log", "w"), stderr=subprocess.STDOUT, env=env))
                procs.append(srv[-1])
            for n in range(3):
                fc.wait(lambda: (fc.ask(admin[n], "MOVE ROLE") or "").startswith("ROLE p"), "a server is up", 8)
            s, x = fc.create_here(client[0]), fc.create_here(client[2])
            slot = xxh(fc.oid_bytes(s), 16) >> 52
            assert fc.transfer(client[0], s, x, 1) == fc.OK
            fc.wait(lambda: fc.balance(client[2], x)[1] == 1000001, "a first transfer settles")
            time.sleep(0.3)

            srv[2].send_signal(signal.SIGSTOP)
            t0 = time.time()
            assert fc.transfer(client[0], s, x, 100) == fc.OK
            fwd[1].shut = True
            fwd[0].late.set()
            assert ctl("move", slot, 1) == "DONE"
            fc.wait(lambda: fwd[0].held, "B's copy on its way")
            if not jump:
                fwd[1].shut = False
                srv[2].send_signal(signal.SIGCONT)
                fc.ask(admin[2], "MOVE REFRESH")
                fc.wait(lambda: fc.ask(admin[2], "MOVE ROLE").split()[2] == "2", "epoch 2")
            assert ctl("move", slot, 0) == "DONE"
            srv[2].send_signal(signal.SIGCONT)
            fc.ask(admin[2], "MOVE REFRESH")
            fc.wait(lambda: fc.balance(client[2], x)[1] == 1000101, "the transfer")
            time.sleep(0.1)
            ms = round((time.time() - t0) * 1000)
            fwd[0].late.clear()
            time.sleep(1)
            got = fc.balance(client[2], x)[1], fc.balance(client[0], s)[1]
            said = open(f"{work}/n2.log").read()
            return got, f"{ms} ms", re.findall(r"epoch (\d) adopted", said)
        finally:
            for q in procs:
                q.kill()
                q.wait()
            for f in fwd:
                f.l.close()


for name, jump in (("stepwise", False), ("jumped", True)):
    for _ in range(ROUNDS):
        print(name, *run(jump), flush=True)
