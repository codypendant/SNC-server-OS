#!/usr/bin/env python3
"""The two contract questions of Rust Stage 3, asked of a real snc_server (docs/RUST_STAGE3_DESIGN.md).

  retry      a session's last sequence number sent again with another request (AFR-R-05)
  mark       a session record with a stored request hash and its mark, as proposed: what this build says
  zero       the same with a hash of 0, which the proposal forbids
  undurable  a transfer to an account whose delete is applied but not durable, then SIGKILL (X-21)
  durable    the control: the same after a durable delete

Usage: entry.py BUILD_DIR [CASE ...]"""
import glob
import os
import shutil
import signal
import socket
import struct
import sys
import tempfile
import time

CASES = sys.argv[2:] or ["retry", "mark", "zero", "undurable", "durable"]
sys.argv = sys.argv[:2]
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests"))
import test_fail_closed as fc  # noqa: E402
import test_missing_log as m  # noqa: E402
import witness_state  # noqa: E402

EXEC, CREATE, DELETE, OPEN = 1, 2, 3, 7
ACCOUNT = 256
DEPOSIT, WITHDRAW, BALANCE, TRANSFER = 1003, 1004, 1006, 1008


class Client:
    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port), 20)
        self.n, self.buf = 0, b""

    def send(self, kind, op=0, target=bytes(16), args=b"", flags=0):
        self.n += 1
        self.s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, self.n, target, 0) + args)

    def recv(self):
        while len(self.buf) < 48 or len(self.buf) < struct.unpack_from("<I", self.buf)[0]:
            b = self.s.recv(1 << 16)
            if not b:
                raise ConnectionError
            self.buf += b
        size, _, flags, st, app = struct.unpack_from("<IBBHH", self.buf)
        r, self.buf = (st, app, flags, self.buf[24:40], self.buf[48:size]), self.buf[size:]
        return r

    def ask(self, *a, **k):
        self.send(*a, **k)
        return self.recv()

    def create(self, cents):
        r = self.ask(CREATE, ACCOUNT, args=account(cents))
        assert r[0] == 0, r
        return r[3]

    def balance(self, oid, flags=0):
        st, _, _, _, body = self.ask(EXEC, BALANCE, oid, flags=flags)
        return struct.unpack_from("<q", body)[0] if st == 0 else f"status {st}"


def account(cents):
    return struct.pack("<qQBB6x64s96s", cents, 1, 0, 0, b"", b"")


def amount(cents, ns=1):
    return struct.pack("<qQ", cents, ns)


def show(r):
    return f"status {r[0]} app {r[1]}{' REPLAYED' if r[2] & 4 else ''}"


def retry(auth, work):
    n = m.Server(f"{work}/retry", auth.args, 1)
    c = Client(n.base)
    a, b = c.create(1000), c.create(1000)
    sid = c.ask(OPEN)[3]
    seq = lambda oid, op, body: c.ask(EXEC, op, oid, sid + struct.pack("<Q", 1) + body, 4)  # noqa: E731
    print("deposit 10 to A, sequence 1:", show(seq(a, DEPOSIT, amount(10))))
    for what, oid, op, body in (("the same again", a, DEPOSIT, amount(10)), ("deposit 500 to A", a, DEPOSIT, amount(500)),
                                ("withdraw 10 from A", a, WITHDRAW, amount(10)), ("deposit 10 to B", b, DEPOSIT, amount(10))):
        print(f"  sequence 1 again, {what}:", show(seq(oid, op, body)), f"A {c.balance(a)} B {c.balance(b)}")
    n.p.kill()
    n.p.wait()


def zero(auth, work):
    mark(auth, work, 0)


def mark(auth, work, value=0x1122334455667788):
    d = f"{work}/mark{value}"
    n = m.Server(d, auth.args, 1)
    c = Client(n.base)
    a = c.create(1000)
    sid = c.ask(OPEN)[3]
    body = sid + struct.pack("<Q", 1) + amount(10)
    assert c.ask(EXEC, DEPOSIT, a, body, 4)[0] == 0
    n.p.kill()
    n.p.wait()
    changed = 0
    for path in glob.glob(f"{d}/wal/s000/*.wal"):
        with open(path, "r+b") as f:
            log = bytearray(f.read(4 << 20))
            at = log.find(sid)
            while at >= 0:
                r = at - 24
                if r >= 0:
                    size, = struct.unpack_from("<I", log, r + 4)
                    if size == 56 + 48 and struct.unpack_from("<I", log, r)[0] == fc.crc32c(log[r + 4:r + size]):
                        struct.pack_into("<Q", log, r + 56, value)
                        struct.pack_into("<H", log, r + 56 + 42, 1)
                        struct.pack_into("<I", log, r, fc.crc32c(log[r + 4:r + size]))
                        changed += 1
                at = log.find(sid, at + 1)
            f.seek(0)
            f.write(log)
    n = m.Server(d, auth.args, 1)
    assert n.up, n.out
    c = Client(n.base)
    other = sid + struct.pack("<Q", 1) + amount(500)
    print(f"{changed} records of the session marked with hash {value:#x}. Sequence 1 again:",
          show(c.ask(EXEC, DEPOSIT, a, body, 4)), "| as deposit 500:", show(c.ask(EXEC, DEPOSIT, a, other, 4)),
          f"| A {c.balance(a)}")
    n.p.kill()
    n.p.wait()


def durable(auth, work):
    undurable(auth, work, 0)


def undurable(auth, work, delete_flags=2):
    d = f"{work}/undurable{delete_flags}"
    n = m.Server(d, auth.args, 2, "--group-commit-us", "3000000")
    c0, c1 = Client(n.base), Client(n.base + 1)
    a, b = c0.create(1000), c1.create(0)
    flood = Client(n.base)
    f = flood.create(0)
    time.sleep(0.2)
    print("delete B, answer once", "applied:" if delete_flags else "durable:", show(c1.ask(DELETE, target=b, flags=delete_flags)))
    print("transfer 100 from A to B, answer once applied:",
          show(c0.ask(EXEC, TRANSFER, a, b + amount(100), flags=2)))
    # Shard 0 fills its log and so flushes at once; shard 1 waits its three seconds.
    out, t = 0, time.time()
    while time.time() - t < 1.0:
        for _ in range(200):
            flood.send(EXEC, DEPOSIT, f, amount(1), 2)
        for _ in range(200):
            flood.recv()
        out += 200
    st, _, flags, _, body = c0.ask(EXEC, BALANCE, a, flags=1)
    print(f"  after {out} other deposits on A's shard: A {struct.unpack_from('<q', body)[0]}, durable {flags & 1}")
    n.p.send_signal(signal.SIGKILL)
    n.p.wait()
    n = m.Server(d, auth.args, 2)
    assert n.up, n.out
    time.sleep(0.3)
    c = Client(n.base)
    print(f"  after SIGKILL and a start: A {c.balance(a)}, B {c.balance(b)}")
    n.p.kill()
    n.p.wait()


work = tempfile.mkdtemp(prefix="snc-stage3-")
auth = witness_state.Authority(m.BUILD, work)
try:
    for case in CASES:
        print(f"--- {case}")
        globals()[case](auth, work)
finally:
    auth.stop() if hasattr(auth, "stop") else None
    shutil.rmtree(work, ignore_errors=True)
