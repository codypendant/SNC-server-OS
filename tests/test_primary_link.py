#!/usr/bin/env python3
"""A primary and a standby made of bytes (docs/REPLICATION.md, SNCREPL6): what a primary says and sends, what it makes of
every answer, and what its clients are told meanwhile.

Usage: test_primary_link.py BUILD [CASE...]
"""
import os
import re
import select
import shutil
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
from test_standby_link import MAGIC, slot_crc

BUILD = sys.argv[1]
WAITS = ["--replica-timeout-ms", "0"]
ALONE = ["--replica-timeout-ms", "400", "--accept-acked-write-loss"]
RECORDS, LENT, PING = 0, 1, 2
OK, OVERLOADED, STANDBY, FENCED = 0, 9, 11, 17
EXEC, CREATE, DELETE, OPEN = 1, 2, 3, 7
APPLIED = 2
NEW = struct.pack("<qQBB6s64s96s", 100, 1, 1, 1, b"", b"e", b"n")
DEPOSIT = struct.pack("<qQ", 1, 1)
nodes = []


class Primary:
    def __init__(self, work, authority, *flags, shards=1):
        nodes.append(self)
        self.port, self.admin, self.at = free_ports(shards)[0], free_ports(1)[0], free_ports(shards)[0]
        self.dir, self.shards, self.authority = f"{work}/d", shards, int(authority.args[-1], 16)
        self.args = [f"{BUILD}/snc_server", "--shards", str(shards), "--port", str(self.port), "--admin-port",
                     str(self.admin), "--data-dir", self.dir, *authority.args]
        self.links = [self.listen(s) for s in range(shards)]
        self.log, self.proc = open(f"{work}/log", "a+"), None
        self.start(*flags)

    def listen(self, shard, backlog=8):
        s = socket.socket()
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        s.bind(("127.0.0.1", self.at + shard))
        s.listen(backlog)
        s.settimeout(10)
        return s

    def start(self, *flags, replica=True):
        to = ["--replica-of", f"127.0.0.1:{self.at}"] if replica else []
        self.proc = subprocess.Popen([*self.args, *to, *flags], stdout=self.log, stderr=subprocess.STDOUT)
        fc.wait(lambda: self.status(), f"the primary serves\n{self.text()}")

    def drop_dialed(self):
        for s in self.links:
            while not waits(s):
                s.accept()[0].close()

    def kill(self):
        self.proc.kill()
        self.proc.wait()
        self.drop_dialed()

    def text(self):
        return open(self.log.name).read()  # a seek of self.log moves the server's place too

    def says(self, line, times=1):
        line = f"snc: {line}\n"
        fc.wait(lambda: self.text().count(line) >= times, f"{times} times: {line}{self.text()}")

    def status(self):
        assert self.proc.poll() is None, self.text()
        return dict(f.split("=") for f in (fc.ask(self.admin, "STATUS") or "").split())

    def shows(self, **want):
        fc.wait(lambda: want.items() <= self.status().items(), f"{want}: {self.status()}")

    def ask(self, kind, op=0, target=bytes(16), args=b"", shard=0, flags=0):
        """Sends a request on a connection of its own, and returns that once the request has run."""
        s = socket.create_connection(("127.0.0.1", self.port + shard), 5)
        s.settimeout(20)
        s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, 1, target, 0) + args)
        time.sleep(0.05)
        return s

    def dialed(self, shard=0):
        """The next connection, and its Hello."""
        s, _ = self.links[shard].accept()
        s.settimeout(10)
        return Link(self, shard, s, exactly(s, 64))

    def fresh(self, **k):
        """A link of now, not one that it has given up already."""
        self.drop_dialed()
        return self.linked(**k)

    def linked(self, shard=0, **k):
        n = self.dialed(shard)
        n.answer(**k)
        return n


def exactly(s, n):
    b = bytearray()
    while len(b) < n:
        more = s.recv(n - len(b))
        assert more, "closed"
        b += more
    return bytes(b)


def rust():
    return "snc_rs_server" in os.path.realpath(f"{BUILD}/snc_server")


def answered(s):
    h = exactly(s, 48)
    size, _, flags, status = struct.unpack_from("<IBBH", h)
    exactly(s, size - 48)
    return status, h[24:40], struct.unpack_from("<Q", h, 40)[0]


def waits(s, for_s=0.0):
    return not select.select([s], [], [], for_s)[0]


class Link:
    def __init__(self, primary, shard, s, hello):
        self.p, self.shard, self.s, self.hello, self.log = primary, shard, s, hello, []

    def answer(self, next_lsn=1, crc=0, status=0, magic=MAGIC, authority=None):
        authority = self.p.authority if authority is None else authority
        self.s.sendall(struct.pack("<8sIIQQ", magic, status, crc, next_lsn, authority))

    def frame(self):
        size, kind, first, last = struct.unpack("<IIQQ", exactly(self.s, 24))
        return kind, first, last, exactly(self.s, size)

    def ack(self, lsn=0, ping=0):
        self.s.sendall(struct.pack("<QQQQ", lsn, 0, 0, ping))

    def take(self, frame, check=True):
        """Checks a frame of records and keeps them as (LSN, checksum)."""
        kind, first, last, data = frame
        assert kind == RECORDS, frame[:3]
        at = 0
        while at < len(data):
            crc, size, lsn, _, more = struct.unpack_from("<IIQHH", data, at)
            assert not check or crc == fc.crc32c(data[at + 4:at + size]), lsn
            assert not self.log or lsn == self.log[-1][0] + 1, (lsn, self.log[-1])
            self.log.append((lsn, crc))
            at += size
        assert not more, "a frame ends inside a group"
        assert (first, last) == (self.log[-1][0] - (last - first), self.log[-1][0])

    def until(self, lsn, ack=True):
        """Follows the stream up to there, acknowledging as a standby does."""
        while not self.log or self.log[-1][0] < lsn:
            f = self.frame()
            if f[0] == PING:
                self.ack(self.log[-1][0] if self.log and ack else 0, f[1])
            elif f[0] == RECORDS:
                self.take(f)
        if ack:
            self.ack(lsn)

    def follow(self, for_s=0.7):
        """Takes and acknowledges what comes in that time."""
        end = time.monotonic() + for_s
        while (left := end - time.monotonic()) > 0:
            if not waits(self.s, left):
                f = self.frame()
                if f[0] == RECORDS:
                    self.take(f)
                self.ack(self.log[-1][0] if self.log else 0, f[1] if f[0] == PING else 0)

    def answers(self, s):
        """The answer to a client, which may wait for this standby."""
        while waits(s):
            self.follow(0.05)
        return answered(s)

    def closed(self, within=10):
        self.s.settimeout(within)
        try:
            while self.s.recv(1 << 16):
                pass
        except ConnectionResetError:
            pass
        return True


def unread(port):
    """Whether a client's bytes, or a client, wait there for a slow shard."""
    all = [line.split() for line in open("/proc/net/tcp")]
    return any(f[1].endswith(f":{port:04X}") and not f[4].endswith(":00000000") for f in all)


def end_of_log(p, shard=0):
    """The last LSN the shard's disk holds, once nothing is under way."""
    def last():
        g = dict(f.split("=") for f in fc.ask(p.admin, "GAUGES").split() if "=" in f)
        of = lambda name: [int(v) for k, v in g.items() if k.endswith(name)]
        return None if unread(p.port + shard) or any(of("wal_undurable")) else of("wal_durable_lsn")[shard]
    was = None
    while was != (was := last()) or was is None:
        time.sleep(0.1)
    return was


def segments(p):
    """The first LSN of each part of shard 0's log."""
    return sorted(int(f[:-4], 16) for f in os.listdir(f"{p.dir}/wal/s000") if f != "spare.tmp")


def crc_of(p, lsn):
    """The checksum of that record in shard 0's log; the frames around it are 72 bytes."""
    log = open(f"{p.dir}/wal/s000/{max(f for f in segments(p) if f <= lsn):016x}.wal", "rb").read()
    at = 0
    while at := log.index(struct.pack("<Q", lsn), at + 1):
        crc, size = struct.unpack_from("<II", log, at - 8)
        if size > 72 and crc == fc.crc32c(log[at - 4:at - 8 + size]):
            return crc


def case_hello(work, auth):
    """What it says of itself, how often it asks a quiet standby, and that an acknowledgement may come in pieces."""
    p = Primary(work, auth, *WAITS, shards=2)
    st = p.status()
    assert (st["role"], st["min_copies"], st["achievable"], st["reduced"]) == ("p", "2", "wait", "1"), st
    assert not os.path.exists(f"{p.dir}/lease_authority")
    history = open(f"{p.dir}/history", "rb").read()[8:24]
    both = [p.dialed(0), p.dialed(1)]
    for shard, n in enumerate(both):
        assert n.hello == struct.pack("<8s16sHHIQ16sQ", MAGIC, bytes.fromhex(st["uuid"]), shard, 2, slot_crc(2), 0,
                                      history, p.authority), n.hello
        n.answer()
    p.says("lease authority verified with a peer")
    assert open(f"{p.dir}/lease_authority", "rb").read()[8:16] == struct.pack("<Q", p.authority)
    p.shows(live="2")
    n, at = both[0], []
    while len(at) < 6:
        kind, first, last, data = n.frame()
        if kind == PING:
            assert (last, data) == (0, b"")
            at.append(time.monotonic())
            for b in struct.pack("<QQQQ", 0, 0, 0, first):
                n.s.sendall(bytes([b]))
    gaps = [b - a for a, b in zip(at, at[1:])]
    assert 0.15 < sorted(gaps)[2] < 0.45, gaps  # the rest may be a slow machine's
    p.shows(live="2")  # the other never answered, and with a timeout of 0 none is given up
    return p


def case_refused(work, auth):
    """Each refusal in words, a new try after a second, and no OK before the standby has the write."""
    p = Primary(work, auth, *WAITS)
    waiting = p.ask(OPEN)
    space = "another space or shard count, or a copy from before the count changed: reseed it"
    other = "it names another lease authority than this primary"
    for why, k in [
        (space, dict(status=1)), (space, dict(status=77)), ("it holds another history than this primary: reseed it",
                                                            dict(status=4)),
        (other, dict(status=5)), (other, dict(authority=p.authority + 1)), (other, dict(authority=0)),
        ("another replication version: a mixed pair does not run", dict(magic=b"SNCREPL5")),
    ]:
        before = p.text().count(f"snc: standby refused shard 0 ({why})\n")
        n = p.linked(**k)
        assert n.closed()
        p.says(f"standby refused shard 0 ({why})", before + 1)
        since = time.monotonic()
        assert not waits(p.links[0], 5)
        assert 0.8 < time.monotonic() - since < 1.5, (why, time.monotonic() - since)
    assert waits(waiting) and p.status()["live"] == "0"
    assert not os.path.exists(f"{p.dir}/lease_authority")
    n = p.linked()
    last = end_of_log(p)
    n.until(last - 1)
    assert waits(waiting, 0.5), "an OK for a write that the standby has not acknowledged"
    n.until(last)
    assert answered(waiting)[0] == OK
    fc.wait(lambda: p.status()["achievable"] == "ha" or n.until(last), "both have it")
    return p


def case_fenced(work, auth):
    """A standby of a newer term has replaced it: every shard leaves, and only the new primary knows what happened."""
    p = Primary(work, auth, *WAITS, shards=2)
    both = [p.linked(0), p.linked(1)]
    asked = [p.ask(CREATE, fc.ACCOUNT, args=NEW, shard=s) for s in (0, 1)]
    ids = []
    for n, s in zip(both, asked):
        n.until(end_of_log(p) and 1)
    ids = [answered(s)[1] for s in asked]
    asked = [p.ask(EXEC, fc.OP_DEPOSIT, ids[0], DEPOSIT), p.ask(EXEC, fc.OP_GET_BALANCE, ids[0]),
             p.ask(EXEC, fc.OP_DEPOSIT, ids[0], DEPOSIT, shard=1), p.ask(CREATE, fc.ACCOUNT, args=NEW, shard=1),
             p.ask(OPEN), p.ask(6, 1, args=struct.pack("<Q", 8) + b"e")]
    assert all(waits(s) for s in asked)
    both[1].s.close()
    n = p.dialed(1)
    assert all(waits(s) for s in asked)
    n.answer(status=3)
    got = [answered(s) for s in asked]
    null = bytes(16)
    assert got == [(FENCED, ids[0], 0), (FENCED, ids[0], 0), (FENCED, ids[0], 0), (FENCED, null, 0),
                   (FENCED, null, 0), (FENCED, null, 0)], got
    p.says("standby refused shard 1 (this primary's term is older: it was replaced)")
    for s in (0, 1):
        p.says(f"shard {s}: fenced (a newer primary exists), leaving the data plane")
        for kind, op, target, args, want in [
            (EXEC, fc.OP_DEPOSIT, ids[0], DEPOSIT, ids[0]), (EXEC, fc.OP_GET_BALANCE, ids[1], b"", ids[1]),
            (CREATE, fc.ACCOUNT, null, NEW, null), (OPEN, 0, null, b"", null),
            (6, 1, null, struct.pack("<Q", 8) + b"e", null),
        ]:
            assert answered(p.ask(kind, op, target, args, s)) == (STANDBY, want, 0), (kind, op)
    st = p.status()
    assert (st["role"], st["achievable"], st["reduced"]) == ("f", "wait", "1"), st
    assert fc.ask(p.admin, "HEALTH").startswith("role=f ")
    assert waits(p.links[1], 1.5), "it dials again"
    both[0].s.close()  # or it would wait for that standby to have everything
    p.proc.send_signal(signal.SIGTERM)
    assert p.proc.wait(20) == 0
    p.start(*WAITS)
    return p


def case_diverged(work, auth):
    """A standby that holds other records is told apart, by the end of its log or by its last record's checksum."""
    p = Primary(work, auth, *WAITS)
    n = p.linked()
    for _ in range(5):
        p.ask(OPEN)
    last = end_of_log(p)
    n.until(last)
    log = n.log
    text = ("standby shard 0 has records this primary does not{} (a primary crash lost them after shipping): "
            "reseed it")
    unknown = "" if rust() else "0"  # C++ ends its words with the 0
    for i, (next_lsn, crc, past) in enumerate([
        (last + 2, 7, f" past LSN {last}"),
        (last + 1, log[-1][1] ^ 1, unknown), (3, log[1][1] ^ 1, unknown),  # it has to read these from its disk
    ]):
        p.kill()
        p.start(*ALONE)
        n = p.linked(next_lsn=next_lsn, crc=crc)
        p.says(text.format(past), 1 if i < 2 else 2)
        assert n.closed()
        p.says("shard 0: standby unreachable, continuing without it", i + 1)
        assert waits(p.links[0], 1.5), "it dials a standby it cannot help"
    p.kill()
    p.start(*ALONE)
    n = p.dialed()
    n.answer(3, log[1][1])  # the right one
    n.log = log[:2]
    n.until(last)
    assert n.log == log
    p.shows(live="1", degraded="0")
    # And of the records that it still has in memory.
    n.until(last)
    s = p.ask(OPEN)
    n.until(last + 1, ack=False)
    n.s.close()
    n = p.linked(next_lsn=last + 2, crc=n.log[-1][1] ^ 1)
    p.says(text.format(f" past LSN {last}"), 2)
    assert answered(s)[0] == OK  # alone

    # What it says it holds is no acknowledgement before the disk has shown that these are the same records.
    p.kill()
    p.start(*WAITS, "--replica-retain-mib", "0")
    n = p.dialed()
    asked = [p.ask(OPEN) for _ in range(5)]
    last = end_of_log(p)
    n.s.close()
    n = p.linked(next_lsn=last - 1, crc=7)
    p.says(text.format(unknown), 3)
    assert n.closed() and all(waits(s) for s in asked)
    return p


def case_claimed(work, auth):
    """A standby's answer to a ping tells what it holds, and that counts no sooner than the disk has shown that these
    are the same records."""
    p = Primary(work, auth, *WAITS, "--replica-retain-mib", "0", "--debug-admin")
    n = p.dialed()
    asked = [(p.ask(OPEN), end_of_log(p))[0] for _ in range(5)]
    last = end_of_log(p)
    n.answer()
    n.until(last, ack=False)
    log = n.log
    n.s.close()
    text = "standby shard 0 has records this primary does not (a primary crash lost them after shipping): reseed it"
    for wrong in (1, 0):
        assert fc.ask(p.admin, "DEBUG CATCHUP-STALL 1") == "OK"
        n = p.linked(next_lsn=last, crc=log[-2][1] ^ wrong)
        assert all(waits(s) for s in asked)
        for _ in range(4):
            kind, at, _, _ = n.frame()
            assert kind == PING
            n.ack(last - 1, at)
        st = p.status()
        assert all(waits(s) for s in asked), f"an OK for what the standby may not hold: {st}"
        assert st["achievable"] == "wait", st
        assert fc.ask(p.admin, "DEBUG CATCHUP-STALL 0") == "OK"
        if wrong:
            p.says(text if rust() else text.replace("does not", "does not0"))
            assert n.closed() and all(waits(s) for s in asked)
            p.kill()
            p.start(*WAITS, "--replica-retain-mib", "0", "--debug-admin")
            asked = [(p.ask(OPEN), end_of_log(p))[0] for _ in range(5)]
            now = end_of_log(p)
            n = p.linked(next_lsn=1)
            n.until(now, ack=False)
            log, last = n.log, now
            n.s.close()
    n.log = log[:-1]
    n.until(last, ack=False)
    assert [answered(s)[0] for s in asked[:-1]] == [OK] * 4 and waits(asked[-1])
    n.ack(last)
    assert answered(asked[-1])[0] == OK
    return p


def case_regressed(work, auth):
    """A standby that lost what it had acknowledged gets it again from the disk, and counts only once it has it."""
    p = Primary(work, auth, *WAITS)
    n = p.linked()
    for _ in range(6):
        p.ask(OPEN)
    last = end_of_log(p)
    n.until(last)
    fc.wait(lambda: p.status()["achievable"] == "ha", "both have it")
    n.s.close()
    log = n.log
    n = p.linked(next_lsn=3, crc=log[1][1])
    n.log = log[:2]
    p.says(f"standby shard 0 came back at LSN 2, below the acknowledged {last}: not ready until it catches up")
    n.until(last, ack=False)
    for _ in range(3):
        kind, at, _, _ = n.frame()
        n.ack(0, at)
        st = p.status()
        assert (st["live"], st["achievable"], st["reduced"]) == ("1", "wait", "1"), st
    n.ack(last)
    p.shows(achievable="ha", reduced="0")
    assert n.log == log
    return p


def case_leave(work, auth):
    """Two copies need a standby that let it serve in the last 0.9 s, by its answer to a ping."""
    p = Primary(work, auth, *WAITS)
    n = p.linked()
    s = p.ask(OPEN)
    n.until(end_of_log(p), ack=False)
    while (f := n.frame())[0] != PING:
        pass
    n.ack(0, f[1])
    time.sleep(1.2)
    n.ack(n.log[-1][0])
    assert answered(s)[0] == OK
    for _ in range(20):
        assert p.status()["achievable"] == "wait"
    while waits(n.s, 0.1) or (f := n.frame())[1] < time.clock_gettime_ns(time.CLOCK_BOOTTIME) - 5 * 10**7:
        pass
    n.ack(0, f[1])
    p.shows(achievable="ha")
    return p


def case_silent(work, auth):
    """A standby that does not take the dial, does not answer the Hello, or owes something for too long, is away."""
    p = Primary(work, auth, *ALONE)
    down, n = "treating it as down", p.dialed()
    p.says(f"standby shard 0 did not answer the handshake: {down}")
    p.says("shard 0: standby unreachable, continuing without it")
    assert answered(p.ask(OPEN))[0] == OK
    n = p.linked()
    while (last := end_of_log(p)) and (n.until(last), p.status()["degraded"])[1] != "0":
        pass
    p.says("shard 0: standby caught up, replication is synchronous again")

    # Everything is answered but the write.
    since, s = time.monotonic(), p.ask(OPEN)
    while True:
        try:
            kind, at, _, _ = n.frame()
            if kind == PING:
                n.ack(0, at)
        except (AssertionError, ConnectionResetError):
            break
    assert 0.3 < time.monotonic() - since < 2
    p.says(f"standby shard 0 stopped acking: {down}")
    assert answered(s)[0] == OK
    p.says("shard 0: standby unreachable, continuing without it", 2)

    # A link that ends counts from then, and a new one only once the standby has everything.
    n = p.linked()
    while (last := end_of_log(p)) and (n.until(last), p.status()["degraded"])[1] != "0":
        pass
    n.s.close()
    s = p.ask(OPEN)
    assert waits(s, 0.25), "alone before it was away for the whole time"
    assert answered(s)[0] == OK
    n = p.fresh(next_lsn=last + 1, crc=n.log[-1][1])
    while (st := p.status())["live"] != "1":
        pass
    assert st["degraded"] != "0", "together again without the last write"
    n.s.close()

    # Nothing is owed but the answer to a ping.
    n = p.linked()
    while (last := end_of_log(p)) and (n.until(last), p.status()["degraded"])[1] != "0":
        pass
    assert n.closed(5)
    p.says(f"standby shard 0 stopped acking: {down}", 2)

    # A port that takes no more connections says nothing to a dial.
    p.links[0].close()
    p.links[0] = p.listen(0, 0)
    full = [socket.socket() for _ in range(4)]
    for f in full:
        f.setblocking(False)
        f.connect_ex(("127.0.0.1", p.at))
    p.says(f"standby shard 0 did not answer the dial: {down}")
    assert answered(p.ask(OPEN))[0] == OK
    return p


def fill(p, mib):
    """Writes about that much log, with nobody waiting."""
    s = socket.create_connection(("127.0.0.1", p.port), 5)
    s.settimeout(20)
    one = struct.pack("<IBBHIIQ16sQ", 48 + len(NEW), CREATE, 0, 0, fc.ACCOUNT, 0, 1, bytes(16), 0) + NEW
    for _ in range(mib * 8):
        s.sendall(one * 512)
        for _ in range(512):
            exactly(s, 48)


def transfers(p, n):
    """Groups of two records, with some of one between them."""
    a, b = (answered(p.ask(CREATE, fc.ACCOUNT, args=NEW))[1] for _ in range(2))
    s = socket.create_connection(("127.0.0.1", p.port), 5)
    s.settimeout(20)
    there, back = (struct.pack("<IBBHIIQ16sQ16sqQ", 80, EXEC, 0, 0, fc.OP_TRANSFER, 0, 1, x, 0, y, 1, 0) * 50
                   for x, y in ((a, b), (b, a)))
    one = struct.pack("<IBBHIIQ16sQ", 64, EXEC, 0, 0, fc.OP_DEPOSIT, 0, 1, a, 0) + DEPOSIT
    for _ in range(n // 1000):
        s.sendall((there + one + back) * 10)
        assert all(answered(s)[0] == OK for _ in range(1010))


def case_disk(work, auth):
    """What is no longer in memory comes from the disk, whole and in order, at the rate asked for and with its pings."""
    p = Primary(work, auth, *ALONE)
    p.says("shard 0: standby unreachable, continuing without it")
    fill(p, 3)
    transfers(p, 8000)
    last = end_of_log(p)
    for flags, least, most in [(["--catchup-mib-s", "3"], 1.8, 20), ([], 0, 5)]:
        p.kill()
        p.start(*ALONE, *flags)
        n = p.linked()
        s, since, pings, size = p.ask(OPEN), time.monotonic(), [time.monotonic()], 0
        while not n.log or n.log[-1][0] <= last:
            f = n.frame()
            if f[0] == PING:
                pings.append(time.monotonic())
                n.ack(n.log[-1][0] if n.log else 0, f[1])
            else:
                n.take(f, check=False)  # that takes longer than the primary waits
                size += len(f[3])
                assert len(f[3]) < (1 << 20) + 4096
                n.ack(n.log[-1][0])
        took = time.monotonic() - since
        assert n.log[0][0] == 1 and size > 6 << 20, (n.log[0], size)
        assert least < took < most, took
        assert max(b - a for a, b in zip(pings, pings[1:] + [time.monotonic()])) < 0.8
        assert answered(s)[0] == OK
        p.shows(degraded="0", live="1")
        assert "stopped acking" not in p.text(), p.text()
        last = end_of_log(p)
    r = dict(f.split("=") for f in fc.ask(p.admin, "RESOURCES").split())
    assert (r["disk_readers"], r["disk_queued"]) == ("0", "0") and int(r["disk_started"]) >= 1, r
    assert int(r["disk_queued_hwm"]) > 0, r
    return p


def case_given_up(work, auth):
    """The disk is read at low priority, on any processor, and no further for a standby that is gone."""
    p = Primary(work, auth, *ALONE)
    p.says("shard 0: standby unreachable, continuing without it")
    assert all(answered(p.ask(OPEN))[0] == OK for _ in range(3))
    p.kill()
    p.start(*ALONE, "--debug-admin")
    fc.ask(p.admin, "DEBUG CATCHUP-STALL 1")
    n = p.linked()
    disk = lambda: re.findall(r"disk_(?:readers|started|stopped_on_cancel)=(\d+)", fc.ask(p.admin, "RESOURCES"))
    fc.wait(lambda: disk() == ["1", "1", "0"], disk())
    threads = {t: os.getpriority(os.PRIO_PROCESS, t) for t in map(int, os.listdir(f"/proc/{p.proc.pid}/task"))}
    reader, = (t for t, nice in threads.items() if nice == 10)
    assert os.sched_getaffinity(reader) == os.sched_getaffinity(0)
    n.s.close()
    p.dialed()
    fc.ask(p.admin, "DEBUG CATCHUP-STALL 0")
    fc.wait(lambda: disk() == ["0", "1", "1"], disk())
    n = p.fresh()
    n.until(end_of_log(p))
    return p


def case_apart(work, auth):
    """What one shard tells another waits until the standby has what it rests on, whatever the other link does."""
    p = Primary(work, auth, *WAITS, shards=2)
    both = [p.linked(0), p.linked(1)]

    def new(shard, cents):
        s = p.ask(CREATE, fc.ACCOUNT, args=struct.pack("<q", cents) + NEW[8:], shard=shard)
        return both[shard].answers(s)[1]

    def balance(shard, account):
        s = p.ask(EXEC, fc.OP_GET_BALANCE, account, shard=shard, flags=1)
        assert (h := exactly(s, 48))[6:8] == b"\0\0", h
        return struct.unpack("<q", exactly(s, struct.unpack("<I", h[:4])[0] - 48)[:8])[0]

    a, b, t, u = new(0, 100), new(1, 100), new(1, 0), new(1, 0)
    # The refund rests on a delete that shard 1's standby lacks.
    gone = p.ask(DELETE, 0, t, shard=1)
    failed = p.ask(EXEC, fc.OP_TRANSFER, a, t + DEPOSIT)
    both[0].follow()
    assert balance(0, a) == 99 and waits(gone)
    both[1].follow()
    both[0].follow()
    assert balance(0, a) == 100 and answered(gone)[0] == OK and not waits(failed)

    def again():
        end_of_log(p)
        p.kill()
        p.start(*WAITS)

    def back(shard):
        log = both[shard].log
        both[shard] = p.linked(shard, next_lsn=log[-1][0] + 1, crc=log[-1][1])
        both[shard].log = log
        both[shard].follow()

    # Killed before the standby has the debit: the start asks for the credit again, but only once it has it.
    p.ask(EXEC, fc.OP_TRANSFER, a, b + DEPOSIT)
    again()
    back(1)
    assert balance(1, b) == 100
    back(0)
    both[1].follow()
    both[0].follow()
    assert (balance(0, a), balance(1, b)) == (99, 101)

    # Killed before the standby has a delete.
    p.ask(DELETE, 0, u, shard=1)
    again()
    back(0)
    p.ask(EXEC, fc.OP_TRANSFER, a, u + DEPOSIT)
    both[0].follow()
    assert balance(0, a) == 98 or not rust()  # C++ does not wait here
    back(1)
    both[0].follow()
    assert balance(0, a) == 99
    return p


def case_little(work, auth):
    """However little may stay in memory, what was just written goes from there to a standby that keeps up."""
    p = Primary(work, auth, *WAITS, "--replica-retain-mib", "0")
    n = p.linked()
    for _ in range(5):
        s = p.ask(OPEN)
        n.until(end_of_log(p))
        assert answered(s)[0] == OK
    assert " disk_started=0 " in fc.ask(p.admin, "RESOURCES"), fc.ask(p.admin, "RESOURCES")
    return p


def case_within(work, auth):
    """A standby that comes back with part of what was written at once gets the rest, and nothing twice."""
    p = Primary(work, auth, *WAITS)
    n = p.linked()
    s = socket.create_connection(("127.0.0.1", p.port), 5)
    s.settimeout(20)
    s.sendall(struct.pack("<IBBHIIQ16sQ", 48, OPEN, 0, 0, 0, 0, 1, bytes(16), 0) * 20)
    n.until(end_of_log(p), ack=False)
    log = n.log
    assert len(log) >= 20
    for lsn, crc in log[2:-1:3]:
        n.s.close()
        n = p.linked(next_lsn=lsn + 1, crc=crc)
        n.log = [(lsn, crc)]
        n.until(log[-1][0], ack=False)
        assert n.log == log[log.index((lsn, crc)):]
    n.ack(log[-1][0])
    assert all(answered(s)[0] == OK for _ in range(20))
    return p


def case_gone(work, auth):
    """Records that a checkpoint has removed cannot be sent, and it says so."""
    p = Primary(work, auth, *ALONE)
    for _ in range(3):
        p.ask(OPEN)
    end_of_log(p)
    p.kill()
    first = f"{p.dir}/wal/s000/" + min(f for f in os.listdir(f"{p.dir}/wal/s000") if f != "spare.tmp")
    p.start("--checkpoint-s", "0.2", replica=False)
    fc.wait(lambda: not os.path.exists(first), "the first segment goes")
    p.kill()
    p.start(*ALONE)
    n = p.linked()
    p.says("standby shard 0 needs WAL records no longer on disk: reseed it")
    assert n.closed()
    p.says("shard 0: standby unreachable, continuing without it")
    assert waits(p.links[0], 1.5), "it dials a standby it cannot help"

    # No log stays for that one, and the last record that a standby has does, or it could not be told from another log.
    assert answered(p.ask(OPEN))[0] == OK
    p.kill()
    p.start(*ALONE, "--checkpoint-s", "0.2")
    n, was = p.linked(), segments(p)
    p.says("standby shard 0 needs WAL records no longer on disk: reseed it", 2)
    fc.wait(lambda: segments(p) and segments(p)[0] > was[0], f"the log goes: {was} {segments(p)}")
    p.kill()
    p.start(*ALONE)
    p.ask(OPEN)
    last = end_of_log(p)
    crc = crc_of(p, last)
    p.kill()
    p.start(*ALONE, "--checkpoint-s", "0.2")
    for _ in range(2):
        n = p.linked(next_lsn=last + 1, crc=crc)
        n.log = [(last, crc)]
        n.follow(1.2)
        assert segments(p)[0] <= last, segments(p)
        n.s.close()
    assert p.text().count("reseed it") == 2, p.text()
    return p


def case_stop(work, auth):
    """A primary that is told to stop waits until its standby has everything, also what nobody waits for."""
    p = Primary(work, auth, *WAITS)
    n = p.linked()
    made = p.ask(CREATE, fc.ACCOUNT, args=NEW)
    n.until(end_of_log(p))
    target = answered(made)[1]
    assert answered(p.ask(EXEC, fc.OP_DEPOSIT, target, DEPOSIT, flags=APPLIED))[0] == OK
    n.until(end_of_log(p), ack=False)
    p.proc.send_signal(signal.SIGTERM)
    time.sleep(0.5)
    assert p.proc.poll() is None, "it left a standby without its last write"
    n.ack(n.log[-1][0])
    assert p.proc.wait(20) == 0
    since = time.monotonic()
    p.start(*WAITS)
    assert time.monotonic() - since > 0.95, "its last run let this standby serve for 1 s"
    return p


def case_replaced(work, auth):
    """Everything asked while it finds out that it was replaced is answered, on whichever shard it is."""
    p = Primary(work, auth, *WAITS, shards=2)
    both = [p.linked(0), p.linked(1)]
    made = p.ask(CREATE, fc.ACCOUNT, args=NEW)
    both[0].until(end_of_log(p))
    target = answered(made)[1]
    one = struct.pack("<IBBHIIQ16sQqQ", 64, EXEC, 0, 0, fc.OP_DEPOSIT, 0, 1, target, 0, 1, 0)
    stop, lost, said = threading.Event(), [], set()

    def writes(s, sent):
        while not stop.is_set():
            s.sendall(one * 4)
            sent.append(4)
            time.sleep(1e-5)

    def client():
        s, sent, n = socket.create_connection(("127.0.0.1", p.port + 1), 5), [], 0
        s.settimeout(2)
        writer = threading.Thread(target=writes, args=(s, sent))
        writer.start()
        try:
            while True:
                said.add(answered(s)[0])
                n += 1
        except TimeoutError:
            writer.join()
            lost.append(sum(sent) - n)

    for again in range(3):  # what is on its way to the other shard just then is little
        if again:
            p.kill()
            p.start(*WAITS)
            both = [p.linked(0), p.linked(1)]
        stop.clear(), lost.clear(), said.clear()
        clients = [threading.Thread(target=client) for _ in range(4)]
        [t.start() for t in clients]
        time.sleep(0.1)
        both[0].s.close()
        p.dialed(0).answer(status=3)
        fc.wait(lambda: STANDBY in said, "replaced")
        time.sleep(0.1)
        stop.set()
        [t.join(20) for t in clients]
        assert lost == [0] * 4 and {FENCED, STANDBY} <= said <= {FENCED, STANDBY, OVERLOADED}, (lost, said)
    return p


def case_lends(work, auth):
    """It lets a standby serve reads only once that one, on this link, has everything that anybody got an OK for."""
    p = Primary(work, auth, *WAITS)
    n, s = p.linked(), p.ask(OPEN)
    end = end_of_log(p)
    n.until(end)
    assert answered(s)[0] == OK

    stamps = iter(range(5, 1000))  # none twice, so a leave says which ask it answers

    def lent(n, acked, last=4):
        """Whether it lets it, asked four times in 0.4 s, or until it does; for nothing but what was asked here."""
        asked, got = set(), []
        for _ in range(last):
            asked.add(stamp := next(stamps))
            n.s.sendall(struct.pack("<QQQQ", acked, stamp, 10**9, 0))
            until = time.monotonic() + 0.1
            while (left := until - time.monotonic()) > 0:
                if not waits(n.s, left):
                    f = n.frame()
                    n.ack(acked, f[1] if f[0] == PING else 0)
                    got += [f[1]] if f[0] == LENT else []
            assert asked.issuperset(got), (asked, got)
            if last > 4 and got:
                break
        return got

    assert lent(n, end, 50)
    for restarted in (False, True):
        n.s.close()
        if restarted:
            p.kill()
            p.start(*WAITS)
        n = p.linked(next_lsn=1)
        early = lent(n, 0) + lent(n, end - 1)
        assert early == [], restarted
        assert lent(n, end, 50), f"restarted: {restarted}"
    return p


def case_stale(work, auth):
    """A standby that starts again with nothing serves no read until it has what its primary answered for."""
    from test_standby_link import Standby

    p = Primary(work, auth, *WAITS)
    os.mkdir(f"{work}/s")
    n = Standby(f"{work}/s", auth, "--space-uuid", p.status()["uuid"], "--standby-reads", "500")
    p.kill()
    p.start(*WAITS, "--debug-admin", "--replica-retain-mib", "0", "--replica-of", f"127.0.0.1:{n.link}", replica=False)
    account = answered(p.ask(CREATE, fc.ACCOUNT, args=NEW))[1]
    assert answered(p.ask(EXEC, fc.OP_DEPOSIT, account, DEPOSIT))[0] == OK
    read = lambda: fc.request_once(n.port, 1, fc.OP_GET_BALANCE, account, b"", 5)[0]
    fc.wait(lambda: read() == OK, "a read")
    try:
        assert fc.ask(p.admin, "DEBUG CATCHUP-STALL 1") == "OK"
        n.kill()
        shutil.rmtree(f"{work}/s/d")
        links = n.text().count("replication link from")
        n.start()
        fc.wait(lambda: n.text().count("replication link from") > links, "a link")
        got, end = set(), time.monotonic() + 1
        while time.monotonic() < end:
            got.add(read())
        assert got == {fc.E_STALE}, got
        assert fc.ask(p.admin, "DEBUG CATCHUP-STALL 0") == "OK"
        fc.wait(lambda: read() == OK, "a read again")
    finally:
        n.kill()
    return p


def case_clocks(work, auth):
    """How often it pings and dials, and how long it waits for a silent standby when nobody says."""
    p = Primary(work, auth, "--accept-acked-write-loss")

    def middle(each, n):
        at = [each() or time.monotonic() for _ in range(n + 1)]
        return sorted(b - a for a, b in zip(at, at[1:]))[n // 2]

    n = p.linked()

    def ping():
        while (f := n.frame())[0] != PING:
            pass
        n.ack(0, f[1])

    assert 0.24 < (took := middle(ping, 9)) < 0.3, took

    def silent():
        n, since = p.linked(), time.monotonic()
        while not n.closed():
            pass
        return time.monotonic() - since

    n.s.close()
    assert 1.9 < (took := min(silent() for _ in range(3))) < 2.3, took
    assert 0.09 < (took := middle(lambda: p.dialed().s.close(), 9)) < 0.15, took
    assert 0.9 < (took := middle(lambda: p.linked(status=1).s.close(), 3)) < 1.2, took
    return p


class Follower:
    """The standby of a cluster's node: takes and acknowledges all that comes, unless told otherwise."""

    def __init__(self, c, node, shards=2):
        self.does, self.authority = "follow", int(c.lease_authority, 16)
        self.ports = [socket.create_server(("127.0.0.1", c.repl[node] + s)) for s in range(shards)]
        self.turns = [threading.Lock() for _ in range(shards)]
        self.threads = [threading.Thread(target=self.run, args=(s,), daemon=True) for s in range(shards)]
        [t.start() for t in self.threads]

    def run(self, shard):
        while self.does != "stop":
            if waits(self.ports[shard], 0.05):
                continue
            s = self.ports[shard].accept()[0]
            s.settimeout(10)
            try:
                n = Link(self, shard, s, exactly(s, 64))
                n.answer(status=3 if self.does == "fence" else 0)
                while self.does in ("follow", "wait"):
                    with self.turns[shard]:
                        if self.does == "follow":
                            n.follow(0.05)
                    time.sleep(0.01)
            except (AssertionError, OSError):
                pass  # the node went
            s.close()

    def now(self, does):
        """From its return on."""
        self.does = does
        for t in self.turns:
            with t:
                pass

    def stop(self):
        self.does = "stop"
        [t.join() for t in self.threads]
        [s.close() for s in self.ports]


def case_moves(work, auth):
    """A slot's seal, unseal or copy waits for the standby: E_OVERLOADED after 10 s, E_FENCED once this node is replaced."""
    from test_moves import Move

    c, ends = fc.Cluster(work), {}

    def start(k):
        if k in ends:
            ends[k].stop()
        c.kill(k)
        ends[k] = Follower(c, k + 1)
        c.start(k, extra=WAITS)
        fc.wait(lambda: "live=2" in (c.ask(k, "STATUS") or ""), f"node {k} has its standby")

    def asked(k, line, fenced=True):
        """Its answer while the standby is silent, and after how long; `fenced`: until the standby refuses this node."""
        ends[k].now("wait")
        if fenced:
            threading.Timer(1, lambda: ends[k].now("fence")).start()
        since = time.monotonic()
        r = fc.ask(c.admin[k], f"MOVE {line}", 30).split()
        return r[0] == "NO" and r[1], round(time.monotonic() - since)

    try:
        m = Move(c)
        c.async_replica = False
        for k in 1, 3:
            c.kill(k + 1)
            start(k)
        m.until("prepared")
        by, epoch = m.is_at()
        seal = f"SEAL {m.slot} {by} 1 {epoch} authority={m.authority}"
        assert (got := asked(1, seal, fenced=False)) == ("E_OVERLOADED", 10), got
        assert (got := asked(1, seal)) == ("E_FENCED", 1), got
        start(1)
        m.until("sealed")
        _, count, digest, *_ = r = m.objects(1, last=1, move=by)
        stage = f"STAGE {m.slot} {by} 0 {epoch} authority={m.authority} 1 {count} {digest} {count} {' '.join(r[5:])}"
        assert (got := asked(3, stage, fenced=False)) == ("E_OVERLOADED", 10), got
        assert (got := asked(3, stage)) == ("E_FENCED", 1), got
        at, text = fc.ask(c.wports[0], "PLACEMENT SYNC").split(" ", 2)[1:]
        text = re.sub(r" move=\S+", "", text)  # nobody moves it any more
        assert fc.ask(c.wports[0], f"PLACEMENT CAS {at} {text}") == "OK"
        assert (got := asked(1, f"UNSEAL {m.slot}")) == ("E_FENCED", 1), got
    finally:
        [e.stop() for e in ends.values()]
        c.stop()


def main():
    names = sys.argv[2:] or [k[5:] for k in globals() if k.startswith("case_")]
    for name in names:
        case = globals()[f"case_{name}"]
        work = tempfile.mkdtemp(prefix="snc-link-")
        auth = witness_state.Authority(BUILD, work)
        try:
            n = fc.in_time(case, work, auth)
            assert n is None or n.proc.poll() is None, n.text()
            print(f"{name}: {case.__doc__.splitlines()[0]}", flush=True)
        finally:
            while nodes:
                nodes.pop().kill()
            auth.stop()
            shutil.rmtree(work)


if __name__ == "__main__":
    main()
