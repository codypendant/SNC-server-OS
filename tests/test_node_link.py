#!/usr/bin/env python3
"""Peer groups made of bytes (docs/CROSS_NODE_EXCHANGE_DESIGN.md, wire v2) around one real server: what it does with the
follow-ups they send. Group 2 is the server; groups 0 and 1 are played here; the map is written to real witnesses.

  away_and_back  a slot moves 0 -> 1 -> 0 and the server adopts only the last map: what group 1 sent under the map between
                 is not run (AFR-R-67)
  stepwise       the same, the server adopting both maps
  restarted      the same, the server restarted at the last map
  unrelated      a transfer whose slots never moved, its answer dropped by that rule, still settles, once
  hinted         a follow-up sent under a newer map has the server ask for that map at once, nobody else telling it to
  backwards      a map with a lower epoch is not adopted, and a start with one is refused

Usage: test_node_link.py BUILD [CASE...]
"""
import contextlib
import re
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

import test_fail_closed as fc
import witness_state
from ports import free_ports
from test_standby_link import oid, slot

BUILD = sys.argv[1]
CREDIT, SETTLE, FORGET, QUERY, BOUNCED = 1009, 1010, 1011, 1012, 1013
DATA, END, SYNC, HEARTBEAT = range(4)
COUNTED_BY_SENDER, COUNTED_BY_RECEIVER = 1, 2
SETTLED = 1
HELLO = "<IHHIIQQQHBBI"
FRAME = "<16s16sIIBBBxI16s"
START = 1000000


def exactly(s, n):
    b = b""
    while len(b) < n:
        d = s.recv(n - len(b))
        if not d:
            raise OSError("closed")
        b += d
    return b


class Peer:
    """Member 0, shard 0 of a one-shard group: takes the server's link, keeps one to it, binds and answers heartbeats."""

    def __init__(self, group, port, to):
        self.group, self.to, self.inc = group, to, 1
        self.lock = threading.RLock()
        self.got, self.rx, self.held = [], 0, 0
        self.conn = self.conn_seq = self.peer = self.crc = None
        self.out, self.seq, self.stop = None, 0, False
        self.listen = socket.create_server(("127.0.0.1", port))
        threading.Thread(target=self.accept, daemon=True).start()
        threading.Thread(target=self.keep, daemon=True).start()

    def accept(self):
        with contextlib.suppress(OSError):
            while True:
                s, _ = self.listen.accept()
                threading.Thread(target=self.read, args=(s,), daemon=True).start()

    def read(self, s):
        with contextlib.suppress(OSError):
            h = struct.unpack(HELLO, exactly(s, 48))
            s.sendall(struct.pack("<IIQQH6x", 0x41434E53, 0, h[6], self.inc, 0))
            with self.lock:
                self.crc, self.conn, self.peer, self.conn_seq, self.rx = h[3], h[6], h[7], h[11], 0
                self.sync()
            while True:
                f = struct.unpack(FRAME, exactly(s, 64))
                with self.lock:
                    if f[5] == DATA:
                        counted = f[6] & COUNTED_BY_SENDER
                        self.rx += counted
                        self.held += counted
                        self.got.append(f)

    def keep(self):
        while not self.stop:
            time.sleep(0.05)
            with self.lock:
                if self.crc is None:
                    continue
                try:
                    if self.out is None:
                        self.seq += 1
                        s = socket.create_connection(("127.0.0.1", self.to), 2)
                        s.sendall(struct.pack(HELLO, 0x324E4353, self.group, 0, self.crc, 2, 1, self.seq, self.inc, 0,
                                              1, 0, self.seq))
                        exactly(s, 32)
                        self.out = s
                        self.sync()
                    self.raw(HEARTBEAT, struct.pack("<QQ", self.conn, self.rx))
                except OSError:
                    self.out = None

    def sync(self):
        if self.out:
            with contextlib.suppress(OSError):
                self.raw(SYNC, struct.pack("<QQ", self.conn, self.rx), struct.pack("<QQ", self.held, self.peer),
                         self.conn_seq)

    def raw(self, kind, source=bytes(16), target=bytes(16), op=0, fail_op=0, n=0, flags=0, epoch=0, args=b""):
        self.out.sendall(struct.pack(FRAME, source, target, op, fail_op, n, kind, flags, epoch, args))

    def send(self, epoch, source, target, op, *args, fail_op=0, flags=COUNTED_BY_SENDER):
        b = struct.pack("<" + "Q" * len(args), *args)
        with self.lock:
            self.held -= flags == COUNTED_BY_RECEIVER
            self.raw(DATA, source, target, op, fail_op, len(b), flags, epoch, b)

    def saw(self, op, source, target):
        with self.lock:
            return [f for f in self.got if (f[2], f[0], f[1]) == (op, source, target)]

    def close(self):
        self.stop = True
        self.listen.close()


class Cluster:
    def __init__(self, work, version):
        self.work, self.version, self.procs, self.peers = work, version, [], []
        p = free_ports(12, span=2)
        self.control = ",".join(f"127.0.0.1:{w}" for w in p[:3])
        self.witness, admin, link, client = p[0], p[3:6], p[6:9], p[9:12]
        self.admin, self.link, self.port = admin[2], link[2], client[2]
        for i, w in enumerate(p[:3]):
            self.procs.append(subprocess.Popen(witness_state.first_start(
                [f"{BUILD}/snc_witness", "--port", str(w), "--state", f"{work}/w{i}", "--id", str(i), "--peers",
                 self.control]), stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT))
        fc.wait(lambda: all(fc.ask(w, "PLACEMENT GET") == "NONE" for w in p[:3]), "the witnesses serve")
        self.ctl("init", "--nodes", ",".join(f"{n + 1}@127.0.0.1:{admin[n]}" for n in range(3)),
                 "--groups", ",".join(f"1:{n + 1}/{link[n]}/{client[n]}" for n in range(3)))
        self.authority = self.ctl("lease-authority")
        self.peers = [Peer(g, link[g], self.link) for g in range(2)]
        self.start()

    def ctl(self, *a):
        r = subprocess.run([f"{BUILD}/snc_ctl", "--control", self.control, *["--placement-v2"] * (self.version == 2), *a],
                           capture_output=True, text=True)
        assert r.returncode == 0, r.stdout + r.stderr
        return r.stdout.strip()

    def start(self, wait=True, control=None):
        self.server = subprocess.Popen(
            [f"{BUILD}/snc_server", "--shards", "1", "--objects", "1000", "--data-dir", f"{self.work}/d", "--control",
             control or self.control, "--node-id", "3", "--admin-port", str(self.admin), "--lease-authority", self.authority],
            stdout=open(f"{self.work}/log", "a"), stderr=subprocess.STDOUT)
        self.procs.append(self.server)
        if wait:
            fc.wait(lambda: (fc.ask(self.admin, "MOVE ROLE") or "").startswith("ROLE p"), "the server serves")
            self.bound()

    def bound(self):
        fc.wait(lambda: self.gauge("xnode_links_bound") == 2, "both links are bound")

    def gauge(self, name):
        g = re.search(rf" s0\.{name}=(\d+)", fc.ask(self.admin, "GAUGES") or "")
        return g and int(g[1])

    def text(self):
        return open(f"{self.work}/log").read()

    def epoch(self):
        return int(fc.ask(self.admin, "MOVE ROLE").split()[2])

    def map(self):
        _, at, text = fc.ask(self.witness, "PLACEMENT SYNC").split(" ", 2)
        runs = [e.split("*") for e in re.search(r"slots=(\S+)", text)[1].split(",")]
        return at, text, [int(g) for g, n in runs for _ in range(int(n))]

    def write(self, epoch, moved, to):
        """Commits a move as the driver does: slot `moved` belongs to group `to` from `epoch` on."""
        at, text, slots = self.map()
        slots[moved] = to
        text = re.sub(r"epoch=\d+", f"epoch={epoch}", text, count=1)
        text = re.sub(r"slots=\S+", "slots=" + ",".join(f"{g}*1" for g in slots), text)
        if self.version == 2:
            text = re.sub(r" arrived=\S+", "", text) + f" arrived={moved}:{epoch:x}:{epoch}"
        assert fc.ask(self.witness, f"PLACEMENT CAS {at} {text}") == "OK"

    def adopt(self, epoch):
        fc.ask(self.admin, "MOVE REFRESH")
        fc.wait(lambda: self.epoch() == epoch, f"epoch {epoch}")

    def jump(self, *steps):
        """Commits every move of `steps` while the server stands still."""
        self.server.send_signal(signal.SIGSTOP)
        for s in steps:
            self.write(*s)
        self.server.send_signal(signal.SIGCONT)
        self.adopt(steps[-1][0])

    def stop(self):
        for p in self.peers:
            p.close()
        for p in self.procs:
            p.kill()
            p.wait()


def made_by(c, group, but=None):
    """An object of that group, in another slot than `but`'s."""
    slots = c.map()[2]
    return next(o for o in map(oid, range(1, 100)) if slots[slot(o)] == group and (but is None or slot(o) != slot(but)))


def pay(peer, epoch, source, x, seq, cents):
    peer.send(epoch, source, x, CREDIT, seq, cents, fail_op=BOUNCED)


def paid(c):
    """A new account of the server, and the object of group 0 that paid it 100: answered, and forgotten for good."""
    x, s = fc.create_here(c.port), made_by(c, 0)
    pay(c.peers[0], 1, s, fc.oid_bytes(x), 1, 100)
    fc.wait(lambda: c.peers[0].saw(SETTLE, fc.oid_bytes(x), s), "the first copy is answered")
    c.peers[0].send(1, s, fc.oid_bytes(x), FORGET, 1)
    other = made_by(c, 0, but=s)
    pay(c.peers[0], 1, other, fc.oid_bytes(x), 1, 1)  # its record is the first to hold the forgetting, which has none
    fc.wait(lambda: c.peers[0].saw(SETTLE, fc.oid_bytes(x), other), "the copy behind it is answered")
    return x, s


def late_copy(c, x, s):
    """Group 1 sends its copy of that payment under epoch 2, and one of its own right behind it."""
    c.bound()
    assert fc.balance(c.port, x) == (fc.OK, START + 101)
    own = made_by(c, 1)
    pay(c.peers[1], 2, s, fc.oid_bytes(x), 1, 100)
    pay(c.peers[1], 3, own, fc.oid_bytes(x), 1, 1)
    fc.wait(lambda: c.peers[1].saw(SETTLE, fc.oid_bytes(x), own), "what came behind it is answered")
    assert fc.balance(c.port, x) == (fc.OK, START + 102), fc.balance(c.port, x)


def case_away_and_back(c):
    x, s = paid(c)
    c.jump((2, slot(s), 1), (3, slot(s), 0))
    assert "epoch 2 adopted" not in c.text()
    late_copy(c, x, s)


def case_stepwise(c):
    x, s = paid(c)
    c.write(2, slot(s), 1)
    c.adopt(2)
    still, y = made_by(c, 0, but=s), fc.create_here(c.port)
    pay(c.peers[0], 1, still, fc.oid_bytes(y), 1, 5)
    fc.wait(lambda: fc.balance(c.port, y) == (fc.OK, START + 5), "what the move does not touch is taken as it was")
    c.write(3, slot(s), 0)
    c.adopt(3)
    late_copy(c, x, s)


def case_restarted(c):
    x, s = paid(c)
    c.server.kill()
    c.server.wait()
    for e, g in (2, 1), (3, 0):
        c.write(e, slot(s), g)
    c.start()
    assert c.epoch() == 3 and "adopted" not in c.text()
    late_copy(c, x, s)


def case_unrelated(c):
    x, far, moving = fc.create_here(c.port), made_by(c, 0), made_by(c, 1)
    peer, b = c.peers[0], fc.oid_bytes(x)
    assert fc.transfer(c.port, x, f"{struct.unpack('<QQ', far)[0]:016x}{struct.unpack('<QQ', far)[1]:016x}", 7) == fc.OK
    fc.wait(lambda: peer.saw(CREDIT, b, far), "the credit arrives")
    c.jump((2, slot(moving), 0), (3, slot(moving), 1))
    c.bound()
    fc.wait(lambda: peer.saw(CREDIT, b, far)[-1][7] == 3, "it is sent again under the new map")
    seq, = struct.unpack_from("<Q", peer.saw(CREDIT, b, far)[0][8])
    peer.send(2, far, b, SETTLE, seq, SETTLED, flags=COUNTED_BY_RECEIVER)
    pay(peer, 3, far, b, 1, 1)
    fc.wait(lambda: peer.saw(SETTLE, b, far), "what came behind the old answer is answered")
    assert not peer.saw(FORGET, b, far), "the old answer was taken"
    peer.send(3, far, b, SETTLE, seq, SETTLED, flags=COUNTED_BY_RECEIVER)
    fc.wait(lambda: peer.saw(FORGET, b, far), "the new answer is taken")
    fc.wait(lambda: c.gauge("xnode_remote_live") == peer.held, "nothing else is counted")
    assert fc.balance(c.port, x) == (fc.OK, START - 6)


class Front:
    """A control member in front of that one, which notes when it was asked for the map."""

    def __init__(self, witness):
        self.witness, self.asked = witness, []
        self.listen = socket.create_server(("127.0.0.1", 0))
        self.name = f"127.0.0.1:{self.listen.getsockname()[1]}"
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            s, _ = self.listen.accept()
            with s, contextlib.suppress(OSError):
                line = s.makefile().readline().strip()
                if line.startswith("PLACEMENT GET"):
                    self.asked.append(time.time())
                s.sendall(((fc.ask(self.witness, line, 5) or "") + "\n").encode())

    def idles(self):
        """Asked once a second, as by a server that knows of no newer map."""
        n, t = len(self.asked), time.time()
        time.sleep(3)
        n = len(self.asked) - n
        assert 1 <= n <= time.time() - t + 2, n


def case_hinted(c):
    x, s, moving = fc.create_here(c.port), made_by(c, 0), made_by(c, 1)
    front = Front(c.witness)
    c.server.kill()
    c.server.wait()
    c.start(control=front.name)
    front.idles()
    n, t = len(front.asked), time.time()
    pay(c.peers[0], 2, s, fc.oid_bytes(x), 1, 7)
    fc.wait(lambda: len(front.asked) >= n + 20, "it asks again and again")
    assert front.asked[n + 19] - t < 10, "no more often than without that word"
    assert c.epoch() == 1
    c.write(2, slot(moving), 0)
    fc.wait(lambda: c.epoch() == 2, "epoch 2")
    fc.wait(lambda: fc.balance(c.port, x) == (fc.OK, START + 7), "the payment is in")
    front.idles()


def case_backwards(c):
    s = made_by(c, 0)
    c.jump((2, slot(s), 1), (3, slot(s), 0))
    c.write(2, slot(s), 1)
    fc.ask(c.admin, "MOVE REFRESH")
    time.sleep(1.5)  # more than one poll
    assert c.epoch() == 3, c.text()
    c.server.kill()
    c.server.wait()
    c.start(wait=False)
    assert c.server.wait(20) != 0
    assert "the stored map is newer than the control plane's" in c.text()


if __name__ == "__main__":
    cases = {n[5:]: f for n, f in globals().items() if n.startswith("case_")}
    for name in sys.argv[2:] or cases:
        for version in 1, 2:
            with tempfile.TemporaryDirectory(prefix="snc-link-") as work:
                c = None
                try:
                    c = Cluster(work, version)
                    cases[name](c)
                finally:
                    if c:
                        c.stop()
            print(f"  {name}: placement v{version}, right")
    print("test_node_link: OK")
