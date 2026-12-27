"""AFR-R-04 with a real snc_server: two requests pipelined on one connection, the second overtaking the first.
Usage: order_tcp.py BUILD_DIR   (docs/AFR_REQUEST_ORDER_DESIGN.md section 2)"""
import os
import random
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
import witness_state  # noqa: E402

BUILD = sys.argv[1]
EXEC, CREATE, DELETE, TOPOLOGY = 1, 2, 3, 4
DEPOSIT, WITHDRAW, GET_BALANCE, TRANSFER = 1003, 1004, 1006, 1008
TRIALS = 100
MAX = (1 << 63) - 1
NAMES = {0: "OK", 1: "E_NOT_FOUND", 6: "E_APP"}


def frame(kind, op=0, args=b"", target=b"\0" * 16, req_id=1):
    return struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, 0, 0, op, 0, req_id, target, 0) + args


def amount(n):
    return struct.pack("<qQ", n, 1)


class Conn:
    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port), 5)
        self.s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.buf = b""

    def answers(self, n):
        """n answers in arrival order: (req_id, status, id, body, owner)."""
        out = []
        while len(out) < n:
            while len(self.buf) < 48 or len(self.buf) < struct.unpack_from("<I", self.buf)[0]:
                c = self.s.recv(1 << 16)
                assert c, "connection closed"
                self.buf += c
            ln = struct.unpack_from("<I", self.buf)[0]
            b, self.buf = self.buf[:ln], self.buf[ln:]
            out.append((struct.unpack_from("<Q", b, 16)[0], struct.unpack_from("<H", b, 6)[0], b[24:40], b[48:],
                        struct.unpack_from("<H", b, 10)[0]))
        return out

    def call(self, *a, **k):
        self.s.sendall(frame(*a, **k))
        return self.answers(1)[0]

    def pair(self, first, second, wait):
        """Statuses of two requests: in one write, or the second only after the first's answer."""
        if wait:
            self.s.sendall(first)
            got = self.answers(1)
            self.s.sendall(second)
            got += self.answers(1)
        else:
            self.s.sendall(first + second)
            got = self.answers(2)
        st = {r[0]: r[1] for r in got}
        return st[1], st[2]


def port_block(n):
    while True:
        b = random.randrange(20000, 32000 - n)
        try:
            for k in range(n):
                with socket.socket() as s:
                    s.bind(("127.0.0.1", b + k))
            return b
        except OSError:
            pass


def main():
    d = tempfile.mkdtemp(prefix="snc-order-")
    port = port_block(4)
    la = srv = None
    try:
        la = subprocess.Popen(witness_state.lease_authority(BUILD, port + 3, f"{d}/la.state"),
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        aid = witness_state.authority_id(BUILD, port + 3)
        log = open(f"{d}/log", "w")
        srv = subprocess.Popen([f"{BUILD}/snc_server", "--port", str(port), "--shards", "2", "--data-dir", f"{d}/n",
                                "--objects", "20000", "--leases", f"127.0.0.1:{port + 3}", "--lease-authority", aid],
                               stdout=log, stderr=log)
        end = time.time() + 20
        while True:
            try:
                conns = [Conn(port), Conn(port + 1)]
                body = conns[0].call(TOPOLOGY)[3]
                break
            except (OSError, AssertionError):
                assert srv.poll() is None and time.time() < end, open(f"{d}/log").read()
                time.sleep(0.05)
        owners = struct.unpack_from("<4096H", body, 8)

        def account(bal):
            """An account owned by shard 1."""
            while True:
                args = struct.pack("<qQBB6s64s96s", bal, 1, 1, 1, b"", b"e", b"n")
                _, st, oid, _, own = conns[1].call(CREATE, 256, args)
                assert st == 0, st
                if own == 1:
                    return oid

        assert set(owners) == {0, 1}
        for how, via, wait in (("pipelined to the other shard's port", 0, False),
                               ("control: pipelined to the owner's port", 1, False),
                               ("control: second sent after the first's answer", 0, True)):
            print(how)
            for name in ("deposit 100, transfer 100", "withdraw all, delete", "deposit 100, delete",
                         "withdraw 100 from Y, transfer 100 X to Y (Y near the maximum)"):
                tally = {}
                for _ in range(TRIALS):
                    near_max = name.endswith("maximum)")
                    a = account(100 if name == "withdraw all, delete" else MAX if near_max else 0)
                    first = frame(EXEC, WITHDRAW if name.startswith("withdraw") else DEPOSIT, amount(100), a, 1)
                    if near_max:
                        second = frame(EXEC, TRANSFER, struct.pack("<16sqQ", a, 100, 1), account(100), 2)
                    elif "transfer" in name:
                        second = frame(EXEC, TRANSFER, struct.pack("<16sqQ", account(0), 100, 1), a, 2)
                    else:
                        second = frame(DELETE, target=a, req_id=2)
                    r = conns[via].pair(first, second, wait)
                    tally[r] = tally.get(r, 0) + 1
                print(f"  {name}: " + ", ".join(
                    f"first {NAMES.get(x, x)} / second {NAMES.get(y, y)} {n}/{TRIALS}" for (x, y), n in sorted(tally.items())))
    finally:
        for p in (srv, la):
            if p is not None:
                p.kill()
                p.wait()
        shutil.rmtree(d, ignore_errors=True)


main()
