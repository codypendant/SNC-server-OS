#!/usr/bin/env python3
"""What a transfer between two shards leaves behind (docs/TRANSFERS.md). Real processes; tests/run_on_engine.py runs it
on snc_rs_server too.

  room     a balance takes no deposit and no transfer that would leave no room for a refund under way
  full     a directory of an older server, where such a deposit went in: the refund waits, over starts, until there is
           room, and the balance never turns negative; with room it is paid at the first start
  source   the last message is lost to a SIGKILL and the source deleted: the recipient's entry ends, and it can be deleted

Usage: test_transfer_room.py BUILD_DIR [CASE ...]"""
import glob
import shutil
import socket
import struct
import sys
import tempfile
import time

CASES = sys.argv[2:] or ["room", "full", "source"]
sys.argv = sys.argv[:2]
import test_missing_log as m  # noqa: E402
import test_retry_refund as rr  # noqa: E402
from test_retry_refund import DELETE, DEPOSIT, EXEC, TRANSFER, WITHDRAW, Client, amount, kill  # noqa: E402

GET, APP, OVERFLOW, MAX = 1002, 6, 2, 2**63 - 1


def start(d, auth):
    return rr.start(d, auth, 2, "--debug-admin")


def stall(n, shard, ms):
    with socket.create_connection(("127.0.0.1", n.admin), 5) as s:
        s.sendall(f"DEBUG STALL {shard} {ms}\n".encode())
        assert s.recv(100) == b"OK\n"


def state(c, oid):
    """Balance, open debits, credits not yet forgotten."""
    r = c.ask(EXEC, GET, oid)
    assert r[0] == 0, r
    return struct.unpack_from("<q", r[5])[0], *struct.unpack_from("<HH", r[5], 36)


def settled(c, oid, want):
    until = time.time() + 10
    while state(c, oid) != want and time.time() < until:
        time.sleep(0.02)
    time.sleep(0.2)
    assert state(c, oid) == want, (state(c, oid), want)


def missing(n):
    c = Client(n.base + 1)
    oid = c.create(0)
    assert c.ask(DELETE, target=oid)[0] == 0
    return oid


def room(auth, work):
    n = start(f"{work}/room", auth)
    c = Client(n.base)
    a, near, far = c.create(MAX), c.create(100), Client(n.base + 1).create(100)
    nobody = missing(n)
    stall(n, 1, 1000)
    assert c.ask(EXEC, TRANSFER, a, nobody + amount(100))[0] == 0
    for r in c.ask(EXEC, DEPOSIT, a, amount(1)), c.ask(EXEC, TRANSFER, near, a + amount(1)):
        assert r[:2] == (APP, OVERFLOW), r
    assert state(c, a) == (MAX - 100, 1, 0), "the stall was over too soon; the case shows nothing"
    settled(c, a, (MAX, 0, 0))
    assert Client(n.base + 1).ask(EXEC, TRANSFER, far, a + amount(1))[0] == 0
    settled(c, far, (100, 0, 0))
    settled(c, near, (100, 0, 0))
    kill(n)


def set_balance(d, oid, cents):
    """In the account's last record."""
    last = 0
    for path in glob.glob(f"{d}/wal/s000/*.wal"):
        with open(path, "r+b") as f:
            log = bytearray(f.read())
            at = log.find(oid)
            while at >= 0:
                r = at - 24  # the ID's place in a record
                size, = struct.unpack_from("<I", log, r + 4)
                if 56 < size <= 512 and struct.unpack_from("<I", log, r)[0] == rr.fc.crc32c(log[r + 4:r + size]):
                    last = r, size
                at = log.find(oid, at + 1)
            if last:
                r, size = last
                struct.pack_into("<q", log, r + 56, cents)
                struct.pack_into("<I", log, r, rr.fc.crc32c(log[r + 4:r + size]))
                f.seek(0)
                f.write(log)
                return
    raise AssertionError("no record")


def full(auth, work):
    for case, (before, held, refused) in enumerate([(MAX - 99, True, False), (MAX, True, True), (MAX - 100, False, False)]):
        d = f"{work}/full{case}"
        n = start(d, auth)
        c = Client(n.base)
        a, far = c.create(1000), Client(n.base + 1).create(5)
        to = Client(n.base + 1).create(MAX) if refused else missing(n)
        stall(n, 1, 20000)
        assert c.ask(EXEC, TRANSFER, a, to + amount(100))[0] == 0
        kill(n)
        set_balance(d, a, before)
        n = start(d, auth)
        c = Client(n.base)
        settled(c, a, (before, 1, 0) if held else (MAX, 0, 0))
        if refused:  # the recipient still knows that it refused
            settled(Client(n.base + 1), to, (MAX, 0, 1))
        if held:
            said = "snc: a refund of 100 waits: the balance is too full; tried again at the next start\n"
            m.fc.wait(lambda: said in n.out + "".join(n.later), "the line in the log")
            assert c.ask(EXEC, DEPOSIT, a, amount(1))[:2] == (APP, OVERFLOW)
            assert Client(n.base + 1).ask(EXEC, TRANSFER, far, a + amount(1))[0] == 0
            settled(c, far, (5, 0, 0))
            assert c.ask(EXEC, WITHDRAW, a, amount(before - (MAX - 100)))[0] == 0
            kill(n)
            n = start(d, auth)
            settled(Client(n.base), a, (MAX, 0, 0))
        if refused:
            settled(Client(n.base), to, (MAX, 0, 0))
        kill(n)


def source(auth, work):
    d = f"{work}/source"
    n = start(d, auth)
    c = Client(n.base)
    a, b = c.create(5), Client(n.base + 1).create(0)
    assert c.ask(EXEC, TRANSFER, a, b + amount(5))[0] == 0
    settled(c, a, (0, 0, 0))
    settled(c, b, (5, 0, 0))
    assert c.ask(DELETE, target=a)[0] == 0
    kill(n)
    n = start(d, auth)
    c = Client(n.base)
    settled(c, b, (5, 0, 0))
    assert c.ask(EXEC, WITHDRAW, b, amount(5))[0] == 0 and c.ask(DELETE, target=b)[0] == 0
    kill(n)


if __name__ == "__main__":
    work = tempfile.mkdtemp(prefix="snc-transfer-room-")
    auth = rr.witness_state.Authority(rr.m.BUILD, work)
    try:
        for case in CASES:
            globals()[case](auth, work)
            print(f"{case}: ok", flush=True)
    finally:
        auth.stop()
        shutil.rmtree(work, ignore_errors=True)
