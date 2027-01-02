#!/usr/bin/env python3
"""Two answers that must stay true (docs/RUST_STAGE3_DESIGN.md, S3-1 and S3-2). Real processes;
tests/run_on_engine.py runs it on snc_rs_server too.

  retry    a session's last sequence number with another request is refused and runs nothing; the same request, also
           with other durability flags, is answered again. Before and after a SIGKILL
  legacy   a record without a request hash is answered as before; one with a client's number stays refused
  refund   a transfer to an account whose delete is not durable: no refund before the delete is, so after a SIGKILL
           the recipient, back again, has the money once
  own      the same on one shard: the refund waits for nothing, and one crash takes both back
  gone     the control: after a durable delete the refund arrives, and stays

Usage: test_retry_refund.py BUILD_DIR [CASE ...]"""
import glob
import os
import shutil
import signal
import socket
import struct
import sys
import tempfile
import time

CASES = sys.argv[2:] or ["retry", "legacy", "refund", "own", "gone"]
sys.argv = sys.argv[:2]
import test_fail_closed as fc  # noqa: E402
import test_missing_log as m  # noqa: E402
import witness_state  # noqa: E402

EXEC, CREATE, DELETE, OPEN = 1, 2, 3, 7
ACCOUNT = 256
DEPOSIT, WITHDRAW, BALANCE, TRANSFER = 1003, 1004, 1006, 1008
UNDURABLE, APPLIED, SEQUENCED = 1, 2, 4  # request flags; in an answer 1 is durable, 4 replayed
BAD_ARGS, EXPIRED = 4, 20


class Client:
    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port), 20)
        self.n, self.buf = 0, b""

    def send(self, kind, what=0, target=bytes(16), args=b"", flags=0, expect=0):
        self.n += 1
        self.s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, what, 0, self.n, target, expect) + args)

    def recv(self):
        while len(self.buf) < 48 or len(self.buf) < struct.unpack_from("<I", self.buf)[0]:
            b = self.s.recv(1 << 16)
            assert b, "the server closed the connection"
            self.buf += b
        size, _, flags, status, app = struct.unpack_from("<IBBHH", self.buf)
        version, = struct.unpack_from("<Q", self.buf, 40)
        r, self.buf = (status, app, flags, self.buf[24:40], version, self.buf[48:size]), self.buf[size:]
        return r

    def ask(self, *a, **k):
        self.send(*a, **k)
        return self.recv()

    def create(self, cents):
        r = self.ask(CREATE, ACCOUNT, args=account(cents))
        assert r[0] == 0, r
        return r[3]

    def balance(self, oid, flags=0):
        r = self.ask(EXEC, BALANCE, oid, flags=flags)
        return struct.unpack_from("<q", r[5])[0] if r[0] == 0 else f"status {r[0]}"


def account(cents):
    return struct.pack("<qQBB6x64s96s", cents, 1, 0, 0, b"", b"")


def amount(cents, ns=1):
    return struct.pack("<qQ", cents, ns)


def kill(n):
    n.p.send_signal(signal.SIGKILL)
    n.p.wait()


def start(d, auth, shards, *flags):
    n = m.Server(d, auth.args, shards, *flags)
    assert n.up, n.out
    return n


def retry(auth, work):
    d = f"{work}/retry"
    n = start(d, auth, 1)
    c = Client(n.base)
    a, b = c.create(1000), c.create(1000)
    sid = c.ask(OPEN)[3]

    def seq(k, kind, what, target, body, flags=0, expect=0):
        return c.ask(kind, what, target, sid + struct.pack("<Q", k) + body, SEQUENCED | flags, expect)

    def others(k, version, same, wrong):
        for flags in (0, APPLIED):
            r = seq(k, *same, flags=flags)
            assert (r[:2], r[2] & 4, r[4]) == ((0, 0), 4, version), (same, flags, r)
        for w in wrong:
            r = seq(k, *w[:4], **(w[4] if len(w) > 4 else {}))
            assert r[0] == BAD_ARGS and r[2] & 4 == 0, (w, r)

    dep = (EXEC, DEPOSIT, a, amount(10))
    first = seq(1, *dep)
    assert first[0] == 0 and first[2] & 4 == 0, first
    wrong = [(EXEC, DEPOSIT, a, amount(500)), (EXEC, DEPOSIT, a, amount(10, 2)), (EXEC, WITHDRAW, a, amount(10)),
             (EXEC, DEPOSIT, b, amount(10)), (EXEC, DEPOSIT, a, amount(10), {"expect": 1}),
             (EXEC, DEPOSIT, a, amount(10) + b"\0"), (CREATE, ACCOUNT, bytes(16), account(10))]
    others(1, first[4], dep, wrong)
    kill(n)
    n = start(d, auth, 1)
    c = Client(n.base)
    others(1, first[4], dep, wrong)
    make = (CREATE, ACCOUNT, bytes(16), account(7))
    new = seq(2, *make)
    assert new[0] == 0 and new[2] & 4 == 0, new
    others(2, 1, make, [(CREATE, ACCOUNT, bytes(16), account(8)), dep])
    assert seq(2, *make)[3] == new[3]
    r = seq(1, *dep)
    assert r[0] not in (0, BAD_ARGS) and r[2] & 4, r  # E_REPLAYED_OLD
    r = seq(3, EXEC, DEPOSIT, a, amount(500))  # the refused request runs under a number of its own
    assert r[0] == 0 and r[2] & 4 == 0, r
    assert (c.balance(a), c.balance(b), c.balance(new[3])) == (1510, 1000, 7)
    kill(n)


def rewrite(d, sid, client, mark):
    """Every record of the session gets this first field and app code, with a right checksum."""
    n = 0
    for path in glob.glob(f"{d}/wal/s000/*.wal"):
        with open(path, "r+b") as f:
            log = bytearray(f.read())
            at = log.find(sid)
            while at >= 0:
                r = at - 24  # the ID's place in a record
                size, = struct.unpack_from("<I", log, r + 4)
                if size == 56 + 48 and struct.unpack_from("<I", log, r)[0] == fc.crc32c(log[r + 4:r + size]):
                    struct.pack_into("<Q", log, r + 56, client)
                    struct.pack_into("<H", log, r + 56 + 42, mark)
                    struct.pack_into("<I", log, r, fc.crc32c(log[r + 4:r + size]))
                    n += 1
                at = log.find(sid, at + 1)
            f.seek(0)
            f.write(log)
    return n


def legacy(auth, work):
    d = f"{work}/legacy"
    n = start(d, auth, 1)
    c = Client(n.base)
    a = c.create(1000)
    sid = c.ask(OPEN)[3]
    ask = lambda k, body: c.ask(EXEC, DEPOSIT, a, sid + struct.pack("<Q", k) + body, SEQUENCED)  # noqa: E731
    assert ask(1, amount(10))[0] == 0
    # A hash of 0 is never stored; read, it is a hash like any other and matches nothing.
    for client, mark, want in ((0, 0, (0, 4)), (77, 0, (EXPIRED, 0)), (0, 1, (BAD_ARGS, 0))):
        kill(n)
        assert rewrite(d, sid, client, mark) == 2
        n = start(d, auth, 1)
        c = Client(n.base)
        r = ask(1, amount(500))
        assert (r[0], r[2] & 4) == want, (client, mark, r)
        assert c.balance(a) == 1010
    assert ask(2, amount(5))[0] == 0  # its next change binds it
    assert ask(2, amount(6))[0] == BAD_ARGS and ask(2, amount(5))[2] & 4
    kill(n)


def refund(auth, work, delete_flags=APPLIED):
    d = f"{work}/refund{delete_flags}"
    n = start(d, auth, 2, "--group-commit-us", "3000000")

    def client(port, cents):  # in TLS mode the first request makes the handshake, and the server waits a second for it
        c = Client(port)
        return c, c.create(cents)

    (c0, a), (c1, b), (flood, f) = client(n.base, 1000), client(n.base + 1, 0), client(n.base, 0)
    assert c1.ask(DELETE, target=b, flags=delete_flags)[0] == 0
    assert c0.ask(EXEC, TRANSFER, a, b + amount(100), flags=APPLIED)[0] == 0
    # Shard 0 fills its log and so writes it at once; shard 1 waits its three seconds.
    t = time.time()
    while time.time() - t < 1:
        for _ in range(200):
            flood.send(EXEC, DEPOSIT, f, amount(1), APPLIED)
        for _ in range(200):
            flood.recv()
    r = c0.ask(EXEC, BALANCE, a, flags=UNDURABLE)
    seen = struct.unpack_from("<q", r[5])[0]
    assert r[2] & 1, "the source's log was not written; the case shows nothing"
    kill(n)
    n = start(d, auth, 2)
    c = Client(n.base)
    want = (900, 100) if delete_flags else (1000, "status 1")
    until = time.time() + 10
    while (c.balance(a), c.balance(b)) != want and time.time() < until:
        time.sleep(0.02)
    time.sleep(0.3)
    got = (c.balance(a), c.balance(b))
    kill(n)
    assert (seen, got) == (want[0], want), (seen, got)


def own(auth, work):
    d = f"{work}/own"
    n = start(d, auth, 1, "--group-commit-us", "2000000")
    c = Client(n.base)
    a, b = c.create(1000), c.create(0)
    c.send(DELETE, target=b, flags=APPLIED)
    c.send(EXEC, TRANSFER, a, b + amount(10), flags=APPLIED)
    got = [c.recv() for _ in range(2)]
    assert [r[0] for r in got] == [0, 0] and not any(r[2] & 1 for r in got), got
    r = c.ask(EXEC, BALANCE, a, flags=UNDURABLE)
    while r[4] == 2:
        r = c.ask(EXEC, BALANCE, a, flags=UNDURABLE)
    assert r[0] == 0 and r[2] == 0 and r[4] == 3, r  # not on disk: created, debited, refunded
    assert struct.unpack_from("<q", r[5])[0] == 1000, r
    kill(n)
    n = start(d, auth, 1)
    c = Client(n.base)
    assert (c.balance(a), c.balance(b)) == (1000, 0)
    kill(n)


def gone(auth, work):
    refund(auth, work, 0)


if __name__ == "__main__":
    work = tempfile.mkdtemp(prefix="snc-retry-refund-")
    auth = witness_state.Authority(m.BUILD, work)
    try:
        for case in CASES:
            globals()[case](auth, work)
            print(f"{case}: ok", flush=True)
    finally:
        auth.stop()
        shutil.rmtree(work, ignore_errors=True)
