#!/usr/bin/env python3
"""A standby and a primary made of bytes (docs/REPLICATION.md, SNCREPL6): every answer to a Hello, stray connections,
records, and how much of a stream it keeps in memory (AFR-R-15, docs/RUST_STAGE4_DESIGN.md section 3).

Usage: test_standby_link.py BUILD [CASE...]
"""
import contextlib
import ctypes
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time

import test_fail_closed as fc
import witness_state
from ports import free_ports

BUILD = sys.argv[1]
MAGIC = b"SNCREPL6"
UUID = bytes(range(1, 17))
HISTORY = bytes(range(17, 33))
PING, LEASE, PROVEN = 2, 1, 3
CREATE, UPDATE, DELETE = 1, 2, 3
ACCOUNT = 256
E_STANDBY = 11
nodes = []


def slot_crc(shards):
    c = (shards ^ 0xFFFFFFFF) & 0xFFFFFFFF
    for b in b"".join(struct.pack("<H", s % shards) for s in range(4096)):
        c = fc._CRC32C[(c ^ b) & 0xFF] ^ c >> 8
    return c ^ 0xFFFFFFFF


def oid(n, lease=1 << 33):
    return struct.pack("<QQ", 1 << 56 | lease, n)


def slot(o):
    hi, lo = struct.unpack("<QQ", o)
    x, y = hi ^ 0x6782737BEA4239B9, lo ^ 0xAF56BC3B0996523A
    p, m = x * y, 2**64 - 1
    h = 16 + int.from_bytes(x.to_bytes(8, "little"), "big") + y + (p & m ^ p >> 64) & m
    h = (h ^ h >> 37) * 0x165667919E3779F9 & m
    return (h ^ h >> 32) >> 52


def record(lsn, kind=UPDATE, version=1, payload=None, target=oid(1), more=False, type_id=ACCOUNT, claim=None):
    payload = (struct.pack("<qQQQ", version, version, 1, 1) + bytes(168)) if payload is None else payload
    size = (56 + len(payload) + 7) & ~7
    body = struct.pack("<IQHHI16sQHHI", size, lsn, kind, int(more), type_id, target, version, 1, 0,
                       len(payload) if claim is None else claim) + payload
    body += bytes(size - 4 - len(body))
    return struct.pack("<I", fc.crc32c(body)) + body


def frame(*records, first=0, last=0, kind=0):
    data = b"".join(records)
    return struct.pack("<IIQQ", len(data), kind, first, last) + data


class Standby:
    def __init__(self, work, authority, *extra, shards=1, env=None):
        nodes.append(self)
        self.port, self.link, self.admin = free_ports(3)
        self.args = [f"{BUILD}/snc_server", "--shards", str(shards), "--port", str(self.port), "--admin-port",
                     str(self.admin), "--standby", str(self.link), "--data-dir", f"{work}/d", "--space-uuid", UUID.hex(),
                     *authority.args, *extra]
        self.env = env
        self.shards, self.authority = shards, int(authority.args[-1], 16)
        self.crc = slot_crc(shards)
        self.log = open(f"{work}/log", "a+")
        self.start()

    def start(self):
        self.proc = subprocess.Popen(self.args, stdout=self.log, stderr=subprocess.STDOUT, env=self.env)
        fc.wait(lambda: self.ask("HEALTH").startswith("role=s"), f"the standby serves\n{self.text()}")

    def ask(self, line):
        assert self.proc.poll() is None, self.text()
        try:
            return fc.ask(self.admin, line) or ""
        except OSError:
            return ""

    def text(self):
        return open(self.log.name).read()

    def kill(self):
        self.proc.kill()
        self.proc.wait()

    def status(self):
        return dict(f.split("=") for f in self.ask("STATUS").split())

    def rss(self):
        return int(re.search(r"VmRSS:\s+(\d+)", open(f"/proc/{self.proc.pid}/status").read())[1]) >> 10

    def dial(self, shard=0):
        s = socket.create_connection(("127.0.0.1", self.link + shard), 5)
        s.settimeout(10)
        return s

    def hello(self, dialed=0, **k):
        h = dict(magic=MAGIC, uuid=UUID, shard=dialed, shards=self.shards, crc=self.crc, term=0, history=HISTORY,
                 authority=self.authority) | k
        return struct.pack("<8s16sHHIQ16sQ", *h.values())

    def answer(self, s):
        """(status, next LSN) of a HelloAck, or None once the connection is closed."""
        try:
            b = s.recv(32, socket.MSG_WAITALL)
        except ConnectionResetError:
            return None
        if len(b) < 32:
            return None
        magic, status, self.last_crc, next_lsn, authority = struct.unpack("<8sIIQQ", b)
        assert (magic, authority) == (MAGIC, self.authority), b
        return status, next_lsn

    def connect(self, dialed=0, **k):
        s = self.dial(dialed)
        s.sendall(self.hello(dialed, **k))
        return s, self.answer(s)


def acked(s, lsn):
    """Reads acknowledgements up to `lsn`, never past it."""
    while True:
        b = s.recv(32, socket.MSG_WAITALL)
        assert len(b) == 32, "the link was dropped"
        durable = struct.unpack("<QQQQ", b)[0]
        assert durable <= lsn, (durable, lsn)
        if durable == lsn:
            return


def pinged(s, at):
    s.sendall(frame(first=at, kind=PING))
    b = s.recv(32, socket.MSG_WAITALL)
    return len(b) == 32 and struct.unpack("<QQQQ", b)[3] == at


def closed(s):
    try:
        return s.recv(1) == b""
    except ConnectionResetError:
        return True


def case_hello(work, auth):
    """Every refusal by its number, and which one wins when several apply; none of them leaves a trace."""
    n = Standby(work, auth, shards=2)
    space, term, history, authority = 1, 3, 4, 5
    assert not os.path.exists(f"{work}/d/history") and not os.path.exists(f"{work}/d/lease_authority")
    for want, k in [
        (space, dict(uuid=bytes(16))), (space, dict(shard=1)), (space, dict(shards=1)), (space, dict(crc=n.crc ^ 1)),
        (space, dict(term=2**64 - 1)), (authority, dict(authority=0)), (authority, dict(authority=n.authority + 1)),
        (space, dict(uuid=bytes(16), authority=0, history=bytes(16))),
        (space, dict(magic=b"SNCREPL5")),
    ]:
        s, got = n.connect(**k)
        assert got == (want, 1), (k, got)
        assert closed(s)
    assert not os.path.exists(f"{work}/d/history") and not os.path.exists(f"{work}/d/lease_authority")
    for _ in range(100):
        s, got = n.connect()
        assert got == (0, 1) and n.last_crc == 0, got
    assert open(f"{work}/d/history", "rb").read()[8:24] == HISTORY
    assert open(f"{work}/d/lease_authority", "rb").read()[8:16] == struct.pack("<Q", n.authority)
    for want, k in [(history, dict(history=UUID)), (authority, dict(history=UUID, authority=0))]:
        assert n.connect(**k)[1] == (want, 1), k
    # An older version's Hello may be shorter than ours.
    t = n.dial()
    t.sendall(b"SNCREPL2")
    assert n.answer(t) == (space, 1)
    assert pinged(s, 7), "the link is untouched"
    fc.wait(lambda: n.status()["live"] == "1", "one shard is linked")
    other, got = n.connect(1)
    assert got == (0, 1)
    fc.wait(lambda: n.status()["live"] == "2", "both are")
    other.close()
    text = n.text()
    for line in [f"the primary names another lease authority (0000000000000000, here {n.authority:016x})",
                 "the primary is on another history (AFR-R-33): reseed this standby",
                 "the primary's term is not a valid one",
                 "refused another replication version: a mixed pair does not run", "replication link from 127.0.0.1"]:
        assert f"snc: standby shard 0: {line}\n" in text, (line, text)
    assert "snc: standby with no WAL adopted its primary's history\n" in text
    assert "snc: lease authority verified with a peer\n" in text
    return n


def store_term(d, term):
    for name in ("superblock.a", "superblock.b"):
        with open(f"{d}/{name}", "r+b") as f:
            for at in (0, fc.SB_SPACING):
                f.seek(at)
                b = bytearray(f.read(fc.SB_SLOT))
                if b[:8] != b"SNCSUPR1":
                    continue
                b[56:64] = struct.pack("<Q", term)
                b[12:16] = bytes(4)
                b[12:16] = struct.pack("<I", fc.crc32c(bytes(b)))
                f.seek(at)
                f.write(b)


def stored(d):
    """The term and the lease block of each slot on disk."""
    all = []
    for at in (0, fc.SB_SPACING):
        with open(f"{d}/superblock.b", "rb") as f:
            f.seek(at)
            b = f.read(fc.SB_SLOT)
        if b[:8] == b"SNCSUPR1":
            all.append(struct.unpack_from("<QQQ", b, 56))
    return sorted(all)


def stored_term(d):
    return stored(d)[-1][0]


def case_term(work, auth):
    """Of its own term it takes the primary and the proof, of an older one neither; of a newer one there is no answer
    while that term is not this node's (docs/AFR_STANDBY_TERM.md)."""
    n = Standby(work, auth)
    n.kill()
    store_term(f"{work}/d", 5)
    n.start()
    assert n.status()["term"] == "5"
    for term in (0, 4):
        assert n.connect(term=term)[1] == (3, 1)
    s, got = n.connect(term=5)
    assert got == (0, 1)
    for term, proven in ((0, "0"), (4, "0"), (6, "0"), (5, "1")):
        s.sendall(frame(first=0, last=term, kind=PROVEN))
        assert pinged(s, 9) and n.status()["proven"] == proven, term
    s = n.dial()
    s.sendall(n.hello(term=9))
    s.settimeout(3)
    got = n.answer(s)
    assert got is None or (got == (0, 1) and n.status()["term"] == "9"), got
    if got:
        assert n.connect(term=8)[1] == (3, 1)
    n.kill()
    store_term(f"{work}/d", 2**64 - 1)
    r = subprocess.run(n.args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=20)
    assert r.returncode != 0 and "the superblock's term is not a valid one" in r.stdout, r
    store_term(f"{work}/d", 2**64 - 2)
    n.start()
    return n


def case_strays(work, auth):
    """AFR-R-42: nothing but an admitted Hello replaces the link; four may wait, a second each."""
    n = Standby(work, auth)
    s, got = n.connect()
    assert got == (0, 1)
    bare, part = n.dial(), n.dial()
    part.sendall(n.hello()[:40])
    n.connect(uuid=bytes(16))
    assert pinged(s, 1)
    time.sleep(0.1)
    late = [n.dial() for _ in range(3)]  # the fifth to wait pushes out the oldest silent one
    time.sleep(0.1)
    bare.settimeout(0.3)
    assert closed(bare), "the oldest silent one goes first"
    part.sendall(n.hello()[40:])
    assert n.answer(part) == (0, 1), "a whole Hello still counts"
    assert closed(s) and pinged(part, 2)
    assert closed(late[-1])
    waited = []
    for _ in range(3):
        c, since = n.dial(), time.monotonic()
        waited.append(closed(c) and time.monotonic() - since)
    assert 0.95 < min(waited) < 1.3, f"a second to say Hello: {waited}"
    assert pinged(part, 3) and n.status()["live"] == "1"
    part.close()
    fc.wait(lambda: n.status()["live"] == "0", "the link ends")
    return n


def case_starts(work, auth):
    """What a standby's start refuses, in C++'s words, and what it does not look at."""
    n = Standby(work, auth)
    s, _ = n.connect()
    s.sendall(frame(record(1, CREATE), record(2, version=2)))
    acked(s, 2)
    n.kill()
    d = f"{work}/d"
    reseed = ("history file (written before AFR-R-33, or damaged), so it may hold another history than its primary's. "
              "Reseed it: clear the directory and start with --seed-from\n")

    def refused(why, args=n.args):
        r = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=20)
        assert r.returncode in (1, 2) and why in r.stdout, (why, r)

    with socket.socket() as taken:
        taken.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        taken.bind(("127.0.0.1", n.link))
        taken.listen()
        os.remove(f"{d}/role")
        sb = [open(f"{d}/superblock.{c}", "rb").read() for c in "ab"]
        refused(f"snc_server: not started: standby cannot listen on 127.0.0.1:{n.link}: Address already in use\n")
        assert not os.path.exists(f"{d}/role"), "the role comes after the ports"
        assert sb == [open(f"{d}/superblock.{c}", "rb").read() for c in "ab"], "and so does the superblock"
    for name, harm, why in [
        ("history", os.remove, f"snc_server: not started: standby data directory {d} holds data but no {reseed}"),
        ("history", lambda f: open(f, "r+b").write(b"xx"),
         f"snc_server: not started: standby data directory {d} holds data but a damaged {reseed}"),
    ]:
        kept = open(f"{d}/{name}", "rb").read()
        harm(f"{d}/{name}")
        refused(why)
        open(f"{d}/{name}", "wb").write(kept)
    # Without a role it enters as one that was a primary: what was proven to that one is forgotten.
    n.start()
    assert open(f"{d}/role").read() == "standby\n" and not os.path.exists(f"{d}/lease_authority")
    s, got = n.connect()
    assert got == (0, 3)
    n.kill()
    kept = open(f"{d}/lease_authority", "rb").read()
    open(f"{d}/lease_authority", "r+b").write(b"xx")
    refused(f"snc_server: not started: damaged lease_authority file in {d}: reseed this directory\n")
    open(f"{d}/lease_authority", "wb").write(kept)
    at = n.args.index("--space-uuid") + 1
    for bad in ("zz", "00" * 16, "01"):
        refused("--space-uuid takes 32 hex digits, not all zero\n", [*n.args[:at], bad, *n.args[at + 1:]])
    n.args[at] = "ff" * 16  # only a new directory takes it
    n.start()
    assert n.status()["uuid"] == UUID.hex()
    return n


def case_records(work, auth):
    """Records in order are applied, logged and acknowledged; anything else ends the link and changes nothing."""
    n = Standby(work, auth)
    s, _ = n.connect()
    s.sendall(frame(record(1, CREATE), record(2, version=2), first=1, last=2))
    acked(s, 2)
    two = record(3, version=3, more=True) + record(4, CREATE, target=oid(2))
    s.sendall(frame(two[:1])[:24])  # a header may come alone
    s.close()
    broken = bytearray(record(3, version=3))
    broken[80] ^= 1
    for what in [record(4, version=3), record(2, version=3), bytes(broken), record(3, version=3)[:-8],
                 bytes(64), record(3, claim=2**20 + 1)]:
        s, got = n.connect()
        assert got == (0, 3), got
        assert n.last_crc == struct.unpack("<I", record(2, version=2)[:4])[0]
        s.sendall(frame(what))
        s.settimeout(1)
        try:
            assert closed(s), what
        except TimeoutError:
            raise AssertionError(f"still linked after {what[:60]}") from None
    assert "snc: standby shard 0: bad record from primary, dropping link\n" in n.text()
    s, _ = n.connect()
    gone = record(5, DELETE, version=9, payload=b"", target=oid(2))
    s.sendall(frame(two) + frame(gone))
    acked(s, 5)
    assert n.ask("AUDIT") == "AUDIT 0 0 0 1 0 0", n.ask("AUDIT")
    assert n.ask("PROMOTE 1") == "NO unknown request"
    for name in ("passes", "triggers", "objects"):
        assert f"s0.intake_resume_{name}=0" in n.ask("GAUGES").split(), name
    # A proof counts only for this term and what is durable here.
    for first, last, proven in [(6, 0, "0"), (5, 1, "0"), (5, 0, "1")]:
        s.sendall(frame(first=first, last=last, kind=PROVEN))
        assert pinged(s, 9) and n.status()["proven"] == proven, (first, last)
    for _ in range(2):
        n.kill()
        n.start()
        s, got = n.connect()
        assert got == (0, 6) and struct.pack("<I", n.last_crc) == gone[:4], "all of it is on the disk"
        assert n.status()["proven"] == "0"
    return n


def stallable(work):
    """The environment of a server whose disk stands still while the file work/STALL exists."""
    subprocess.run(["cc", "-shared", "-fPIC", "-o", f"{work}/stall.so",
                    os.path.join(os.path.dirname(os.path.abspath(__file__)), "stall_writes.c")], check=True)
    env = dict(os.environ, LD_PRELOAD=f"{work}/stall.so", STALL=f"{work}/STALL")
    stall(work, "/wal/")
    lost = subprocess.run([sys.executable, "-c", "import os; os.pwrite(999, b'x', 0)"], env=env, capture_output=True, text=True)
    os.remove(f"{work}/STALL")
    assert lost.returncode == -signal.SIGABRT and "stall_writes: which file is 999? -1: " in lost.stderr, lost
    return env


def stall(work, where):
    """From now on the disk stands still for the files with that in their path."""
    with open(f"{work}/word", "w") as f:
        f.write(where)
    os.rename(f"{work}/word", f"{work}/STALL")


def case_disk(work, auth):
    """While the disk stands still, no answer names more than what is on it."""
    stall = f"{work}/STALL"
    n = Standby(work, auth, env=stallable(work))
    s, _ = n.connect()
    s.sendall(frame(record(1, CREATE), record(2, version=2)))
    acked(s, 2)
    open(stall, "w").close()
    s.sendall(frame(record(3, version=3)) + frame(first=7, kind=PING))
    s.settimeout(0.5)
    try:
        while True:
            assert struct.unpack("<QQQQ", s.recv(32, socket.MSG_WAITALL)) == (2, 0, 0, 7)
    except TimeoutError:
        pass
    s = n.dial()
    s.sendall(n.hello())
    s.settimeout(1)
    try:
        raise AssertionError(f"a Hello answered during a write: {n.answer(s)}")
    except TimeoutError:
        os.remove(stall)
    s.settimeout(10)
    assert n.answer(s) == (0, 4)
    s.sendall(frame(record(4, version=4)))
    acked(s, 4)
    return n


def case_unknown(work, auth):
    """A record of no known kind ends the link. An object that no type here can hold ends the server: nothing of it is
    acknowledged or stored."""
    n = Standby(work, auth)
    name = "%016x-%016x" % struct.unpack("<QQ", oid(1))
    for what, of in [(record(1, 9), None), (record(1, CREATE, type_id=777), 777),
                     (record(1, CREATE, payload=bytes(8)), 256)]:
        s, got = n.connect()
        assert got == (0, 1), got
        s.sendall(frame(what))
        assert closed(s)
        if of is None:
            assert "bad record from primary, dropping link\n" in n.text() and n.ask("HEALTH")
            continue
        assert n.proc.wait(20) == -signal.SIGABRT
        assert f"snc recovery: invalid object image for {name} (type {of})\n" in n.text(), n.text()
        n.start()
    return n


def case_half(work, auth):
    """Of a group with anything wrong in it nothing is taken, and the standby goes on; a group has at most 4 records."""
    n = Standby(work, auth)
    s, _ = n.connect()
    s.sendall(frame(record(1, CREATE)))
    acked(s, 1)
    good, broken = record(2, version=2, more=True), bytearray(record(3, version=3))
    broken[80] ^= 1
    for group in [good, good + bytes(broken), good + record(4, version=3), good + record(2, version=3),
                  b"".join(record(i, version=i, more=i < 6) for i in range(2, 7))]:
        s, got = n.connect()
        assert got == (0, 2), got
        s.sendall(frame(group))
        assert closed(s)
    s, got = n.connect()
    assert got == (0, 2), got
    s.sendall(frame(b"".join(record(i, version=i, more=i < 5) for i in range(2, 6))))
    acked(s, 5)
    return n


def case_cut(work, auth):
    """The link is cut at every byte of a frame with two groups; the standby holds whole groups and goes on from there."""
    n = Standby(work, auth)
    lsn, version = 1, 0
    size = len(record(1))
    for cut in [*range(0, 25), *range(25, 24 + 3 * size + 1, 37)]:
        pair = record(lsn, version=version + 1, more=True) + record(lsn + 1, version=version + 2)
        s, got = n.connect()
        assert got == (0, lsn), (cut, got, lsn)
        s.sendall(frame(pair, record(lsn + 2, version=version + 3))[:cut])
        s.shutdown(socket.SHUT_WR)
        while s.recv(4096):
            pass
        took = 0 if cut < 24 + 2 * size else 2 if cut < 24 + 3 * size else 3
        lsn, version = lsn + took, version + took
    assert lsn > 1
    return n


def case_memory(work, auth):
    """A frame that claims 4 GiB, groups that never end, a record above 1 MiB: none fills the memory or is taken."""
    n = Standby(work, auth, "--wal-buffer-budget-bytes", str(8 << 20))
    base = n.rss()
    for start in [b"", record(1, CREATE)[:56]]:
        s, got = n.connect()
        s.sendall(struct.pack("<IIQQ", 0xFFFFFFF0, 0, 1, 1) + start)
        try:
            for _ in range(256):
                s.sendall(bytes(1 << 20))
        except OSError:
            pass
        assert n.rss() - base < 64, (base, n.rss())
    s, got = n.connect()
    assert got == (0, 1)
    endless = [record(i + 1, version=i + 1, more=True) for i in range(5)]
    s.sendall(frame(*endless))
    assert closed(s)
    s, got = n.connect()
    assert got == (0, 1)
    with contextlib.suppress(OSError):
        s.sendall(frame(record(1, CREATE, payload=bytes((1 << 20) + 8))))
    assert closed(s) and n.connect()[1] == (0, 1)
    return n


def case_budget(work, auth):
    """A budget smaller than one group still lets every group in."""
    n = Standby(work, auth, "--wal-buffer-budget-bytes", "1")
    s, _ = n.connect()
    groups = [record(2 * i + 1, version=2 * i + 1, more=True) + record(2 * i + 2, version=2 * i + 2) for i in range(300)]
    s.sendall(frame(*groups) + frame(first=5, kind=PING))
    acked(s, 600)
    return n


def case_unread(work, auth):
    """A primary that asks and never reads gets one answer once its connection is full, not one for each question."""
    n = Standby(work, auth)
    s = socket.socket()
    s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
    s.connect(("127.0.0.1", n.link))
    s.settimeout(30)
    s.sendall(n.hello())
    asked = 0

    def ask(times):
        nonlocal asked
        for _ in range(times):
            asked += 1
            s.sendall(frame(first=asked, kind=PING))
            at = time.perf_counter() + 4e-5  # or many are answered as one
            while time.perf_counter() < at:
                pass

    def waiting():
        """Bytes the standby's side has not got rid of."""
        for line in open("/proc/net/tcp"):
            f = line.split()
            if f[1].endswith(f":{n.link:04X}") and f[2].endswith(f":{s.getsockname()[1]:04X}"):
                return int(f[4].split(":")[0], 16)

    full = [-1, 0, 1]
    while len(set(full)) > 1:  # once alone may be a standby that got no CPU
        full = [*full[1:], waiting()]
        ask(5000)
    since = asked
    ask(5000)
    late, at, answers = 0, 0, s.makefile("rb")
    assert answers.read(32)[:12] == MAGIC + bytes(4)
    while at != asked:
        b = answers.read(32)
        assert len(b) == 32, "the link was dropped"
        at = struct.unpack("<QQQQ", b)[3]
        late += at > since
    assert late <= 2, f"{late} answers were kept"
    return n


def case_clients(work, auth):
    """No client is served, and each request is told so as C++ tells it."""
    n = Standby(work, auth, shards=2)
    near, null = oid(1), bytes(16)
    lookup = struct.pack("<II", 1, 0) + b"k"
    seq = near + struct.pack("<Q", 1)
    ok, bad, standby = 0, 4, 11
    for kind, flags, op, target, args, want in [
        (1, 0, 1006, near, b"", (standby, near)), (1, 0, 1003, near, bytes(16), (standby, near)),
        (1, 1, 1006, near, b"", (standby, near)), (1, 0, 9, null, b"", (standby, null)),
        (1, 4, 1003, near, seq + bytes(16), (standby, near)), (1, 4, 1003, near, b"", (bad, null)),
        (2, 0, 256, null, bytes(184), (standby, null)), (2, 0, 256, near, bytes(184), (standby, null)),
        (2, 0, 9, null, b"", (standby, null)), (3, 0, 0, near, b"", (standby, near)),
        (4, 0, 0, null, b"", (ok, null)), (5, 0, 0, null, b"", (ok, null)),
        (6, 0, 1, null, lookup, (standby, null)), (6, 0, 77, null, lookup, (standby, null)),
        (6, 0, 1, null, b"", (bad, null)), (6, 0, 1, null, lookup + bytes(400), (standby, null)),
        (7, 0, 0, null, b"", (standby, null)), (7, 0, 0, null, b"x", (bad, null)), (9, 0, 0, near, b"", (bad, near)),
    ]:
        for shard in (0, 1):
            with socket.create_connection(("127.0.0.1", n.port + shard), 5) as c:
                c.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, 42, target, 0) + args)
                h = c.recv(48, socket.MSG_WAITALL)
            _, _, rflags, status, app, owner, _, req, rid, version = struct.unpack("<IBBHHHIQ16sQ", h)
            assert (status, rid, app, req, version) == (*want, 0, 42, 0), (kind, op, h)
            sent_on = kind in (1, 2, 3, 9) and (kind != 2 or target != null) and (want[0] != bad or kind == 9)
            assert rflags == (2 if sent_on and shard != slot(target) % 2 else 0), (kind, op, shard, rflags)
            assert owner == slot(rid) % 2
    st = n.status()
    want = dict(role="s", term="0", shards="2", live="0", degraded="0", blocked="0", epoch="1", unproven="0", proven="0",
                min_copies="1", achievable="wait", writes_waiting="0", reduced="0", leases="0-0", uuid=UUID.hex())
    assert st == want, st
    assert n.ask("AUDIT") == "AUDIT 0 0 0 1 0 0", n.ask("AUDIT")
    text = n.text()
    assert f"space uuid {UUID.hex()}  standby, listening on {n.link}-{n.link + 1}\n" in text, text
    return n


def case_reduced(work, auth):
    """Two copies are kept only while the primary that proved the pair is there."""
    n = Standby(work, auth, "--replica-of", f"127.0.0.1:{free_ports(1)[0]}", "--replica-timeout-ms", "0")
    said = lambda: tuple(n.status()[k] for k in ("min_copies", "live", "proven", "reduced"))
    s, _ = n.connect()
    assert said() == ("2", "1", "0", "1"), said()
    s.sendall(frame(kind=PROVEN))
    assert pinged(s, 9) and said() == ("2", "1", "1", "0"), said()
    s.close()
    fc.wait(lambda: said() == ("2", "0", "1", "1"), f"its primary is gone: {said()}")
    return n


def case_asks(work, auth):
    """It asks for its leave to serve reads in time although the primary sends nothing, and rests meanwhile."""
    n = Standby(work, auth, "--standby-reads", "1200")
    used = lambda: sum(int(t) for t in open(f"/proc/{n.proc.pid}/stat").read().split()[13:15]) / os.sysconf("SC_CLK_TCK")
    s, _ = n.connect()
    was, asked = used(), []
    for _ in range(8):
        durable, at, reads, ping = struct.unpack("<QQQQ", s.recv(32, socket.MSG_WAITALL))
        assert (durable, reads, ping) == (0, 1200 * 10**6, 0)
        asked.append(at / 1e9)
    apart = [b - a for a, b in zip(asked, asked[1:])]
    assert min(apart) >= 0.3 and sum(apart) < 2.6, apart
    assert used() - was < 0.5, used() - was
    return n


def case_span(work, auth):
    """A leave to serve reads ends before the time it asked for has passed, counted from when it asked."""
    n = Standby(work, auth, "--standby-reads", "1000")
    s, _ = n.connect()
    s.sendall(frame(record(1, CREATE)))
    read = lambda: fc.request_once(n.port, 1, fc.OP_GET_BALANCE, oid(1), b"", 5)[0]
    durable = 0
    while durable != 1 or not asked:
        durable, asked, reads, _ = struct.unpack("<QQQQ", s.recv(32, socket.MSG_WAITALL))
    assert (reads, read()) == (10**9, fc.E_STALE)
    s.sendall(frame(first=asked, kind=LEASE))
    fc.wait(lambda: read() == fc.OK, "a read")
    served = 0
    while True:
        at = time.clock_gettime_ns(time.CLOCK_BOOTTIME)
        if read() != fc.OK:
            break
        served = at - asked
        time.sleep(0.005)
    assert 6 * 10**8 < served <= 9 * 10**8, served
    return n


def case_apart(work, auth):
    """Each shard has its own leave to serve reads, wherever the client asks."""
    n = Standby(work, auth, "--standby-reads", "1000", shards=2)
    ids = [next(o for o in map(oid, range(1, 99)) if slot(o) % 2 == shard) for shard in (0, 1)]
    read = lambda shard, o: fc.request_once(n.port + shard, 1, fc.OP_GET_BALANCE, o, b"", 5)[0]
    links = [n.connect(shard)[0] for shard in (0, 1)]
    for s, o in zip(links, ids):
        s.sendall(frame(record(1, CREATE, target=o)))
    durable = 0
    while durable != 1 or not asked:
        durable, asked, _, _ = struct.unpack("<QQQQ", links[1].recv(32, socket.MSG_WAITALL))
    links[1].sendall(frame(first=asked, kind=LEASE))
    fc.wait(lambda: read(1, ids[1]) == fc.OK, "a read")
    got = [[read(shard, o) for o in ids] for shard in (0, 1)]
    assert got == [[fc.E_STALE, fc.OK]] * 2, got
    return n


def promoted(n, how="PROMOTE"):
    """How long that took."""
    since = time.monotonic()
    n.proc.send_signal(signal.SIGUSR1) if how == "SIGUSR1" else fc.wait(lambda: n.ask(how) == "OK", "OK")
    fc.wait(lambda: n.status()["role"] == "n", n.text())
    return time.monotonic() - since


def balance(port, target):
    status, _, _, body = fc.request(port, 1, fc.OP_GET_BALANCE, target)
    return status, struct.unpack_from("<q", body)[0] if status == fc.OK else None


def refused(n, why, times=1):
    said = f"promote refused: {why}\n"
    fc.wait(lambda: n.ask("PROMOTE") == "OK", "OK")
    fc.wait(lambda: n.text().count(said) >= times, f"{said} in {n.text()}")
    assert n.status()["role"] == "s"


def case_promote(work, auth):
    """It serves once every leave that it gave its primary is over, from what its disk holds, and turns the old one away."""
    n = Standby(work, auth, shards=2)
    refused(n, "promote: this standby never verified its lease authority with a primary (no handshake or seed): not promoted")
    assert n.ask("PROMOTE 1") == "NO unknown request"
    (s, got), (other, _) = n.connect(), n.connect(1)
    assert got == (0, 1)
    mine = next(o for i in range(99) if slot(o := oid(i, 9)) % 2 == 0)
    s.sendall(frame(record(1, CREATE, target=mine), record(2, version=2, target=mine), first=1, last=2))
    acked(s, 2)
    auth.proc.send_signal(signal.SIGSTOP)
    fc.wait(lambda: n.ask("PROMOTE") == "OK", "OK")
    fc.wait(lambda: n.text().count("promote refused: ") == 2, n.text(), 30)
    assert pinged(s, 7) and pinged(other, 7), "nothing changed without a lease block"
    auth.proc.send_signal(signal.SIGCONT)
    assert balance(n.port, mine)[0] == E_STANDBY
    assert pinged(other, 8)
    since = time.monotonic()
    fc.wait(lambda: n.ask("PROMOTE") == "OK", "OK")
    promoted(n)  # asked again while the first waits
    took = time.monotonic() - since
    assert 0.9 < took < 3, took
    assert closed(s) and closed(other)
    st = n.status()
    assert (st["term"], st["live"], st["min_copies"], st["achievable"]) == ("1", "0", "1", "local"), st
    lo, hi = map(int, st["leases"].split("-"))
    assert 0 < lo < hi, st
    assert balance(n.port, mine) == (fc.OK, 2) == balance(n.port + 1, mine)
    for port in (n.port, n.port + 1):
        status, _, new, _ = fc.request(port, 2, ACCOUNT, args=struct.pack("<qQBB6s64s96s", 1, 1, 1, 1, b"", b"e", b"n"))
        lease = int.from_bytes(new[:7], "little")
        assert status == fc.OK and lo <= lease < hi, (status, new, lo, hi)
    for want, term in ((3, 0), (1, 1), (1, 2)):
        for shard in (0, 1):
            assert n.connect(shard, term=term)[1] == (want, 0) and n.last_crc == 0, (want, term)
    assert n.ask("PROMOTE") == n.ask("PROMOTE 1") == "NO not a standby"
    n.proc.send_signal(signal.SIGUSR1)
    assert open(f"{work}/d/role").read().startswith("primary")
    assert len(re.findall(r"^promoted to primary: term 1, in [0-9.]+s$", n.text(), re.M)) == 1, n.text()
    assert n.status()["term"] == "1"
    return n


def case_settles(work, auth):
    """It takes the new term only once its disk has all that it was sent, and serves only once its disk has that term."""
    n, mine = Standby(work, auth, env=stallable(work)), oid(1, 9)
    s, _ = n.connect()
    s.sendall(frame(record(1, CREATE, target=mine), record(2, version=2, target=mine), first=1, last=2))
    acked(s, 2)
    stall(work, "/wal/")
    s.sendall(frame(record(3, version=3, target=mine), first=3, last=3))
    time.sleep(0.2)
    n.proc.send_signal(signal.SIGUSR1)
    for where in ("/wal/", "/superblock."):
        stall(work, where)
        end = time.monotonic() + 2
        while time.monotonic() < end:
            assert stored_term(f"{work}/d") == 0 and "promoted" not in n.text(), (where, n.text())
            if where != "/wal/":  # there a shard may stand still with its disk
                assert balance(n.port, mine)[0] == E_STANDBY
    os.remove(f"{work}/STALL")
    fc.wait(lambda: balance(n.port, mine) == (fc.OK, 3), n.text())
    fc.wait(lambda: "\npromoted to primary" in n.text(), n.text())  # a shard serves before that, STATUS says it after
    (was, (term, lo, hi)), st = stored(f"{work}/d"), n.status()  # one write, with both
    assert (was, term) == ((0, 0, 0), 1) and 0 < lo < hi and st["leases"] == f"{lo}-{hi}", (was, term, lo, hi, st)
    return n


def case_turns(work, auth):
    """A promotion, a new term of its primary and a checkpoint run one at a time: the first of them decides."""
    from test_witness_talk import Record, Witness

    for first in ("promotion", "term"):
        d, says = f"{work}/{first}", Record()
        os.mkdir(d)
        says.space, says.term, w = UUID.hex(), 1, Witness(says)
        n = Standby(d, auth, "--replica-of", f"127.0.0.1:{free_ports(2)[0]}", "--replica-timeout-ms", "0", "--witness",
                    f"127.0.0.1:{w.at}", "--checkpoint-s", "0.05", env=stallable(d))
        s, _ = n.connect()
        s.sendall(frame(kind=PROVEN))
        fc.wait(lambda: n.status()["proven"] == "1", "proven")
        checkpoints = lambda: n.text().count("\ncheckpoint: ")
        auth.proc.send_signal(signal.SIGSTOP)  # a promotion waits there, and still answers Hellos
        stall(d, "/superblock.")
        asked = [lambda: n.ask(f"PROMOTE 1 {UUID.hex()}"), lambda: n.dial().sendall(n.hello(term=5)) or "OK"]
        taken = None
        for step in asked if first == "promotion" else asked[::-1]:
            assert step() == "OK"
            time.sleep(0.5)
            taken = checkpoints() if taken is None else taken
        auth.proc.send_signal(signal.SIGCONT)
        time.sleep(0.5)
        assert checkpoints() == taken and stored_term(f"{d}/d") == 0, n.text()
        os.remove(f"{d}/STALL")
        fc.wait(lambda: checkpoints() > taken + 3, n.text())
        adopted = "adopted its primary's term 5 (was 0)\n"
        if first == "promotion":
            want = ("p", "1", 1, 0)
            fc.wait(lambda: re.search(r"^witness: recorded NOT READY \(this primary was promoted\) at v=\d+$", n.text(), re.M),
                    n.text())
        else:
            fc.wait(lambda: re.search(r"^promote refused: (promote: )?term 1 is not ", n.text(), re.M), n.text())
            want = ("s", "5", 0, 1)
        text = n.text()
        assert (*map(n.status().get, ("role", "term")), text.count("\npromoted to"), text.count(adopted)) == want, text
        assert stored_term(f"{d}/d") == int(want[1])
    return n


def case_late(work, auth):
    """A term that the disk is slow to take is not answered in the meantime, and a stop waits for it."""
    n = Standby(work, auth, env=stallable(work))
    for k in ({"uuid": HISTORY}, {"shards": 2}, {"crc": 0}, {"authority": 1}, {"magic": b"SNCREPL5"}):
        s = n.dial()
        s.sendall(n.hello(term=9, **k))
        s.settimeout(3)
        assert (n.answer(s) or [1])[0] != 0, k
    stall(work, "/superblock.")
    s = n.dial()
    s.sendall(n.hello(term=5))
    since = time.monotonic()
    assert n.answer(s) is None and 0.9 < time.monotonic() - since < 3, time.monotonic() - since
    assert n.status()["term"] == "0" and stored_term(f"{work}/d") == 0
    n.proc.send_signal(signal.SIGTERM)
    time.sleep(1)
    assert n.proc.poll() is None
    os.remove(f"{work}/STALL")
    assert n.proc.wait(10) == 0 and stored_term(f"{work}/d") == 5, n.text()
    n.start()
    assert n.status()["term"] == "5"
    return n


def case_one_term(work, auth):
    """STATUS never shows the proof of one term beside another, not even if the term changes while it asks the shards."""
    n = Standby(work, auth, shards=2)
    if "snc_rs_server" not in os.path.realpath(n.args[0]):
        return n  # test_standby_term.cpp holds a shard there

    def proved(term):
        links = [n.connect(i, term=term)[0] for i in (0, 1)]
        for s in links:
            s.sendall(frame(last=term, kind=PROVEN))
            assert pinged(s, 9)
        return links

    tasks = f"/proc/{n.proc.pid}/task"
    threads = lambda: {int(t): open(f"{tasks}/{t}/comm").read() for t in os.listdir(tasks)}
    ptrace = ctypes.CDLL(None, use_errno=True).ptrace

    def trace(what, thread):
        assert ptrace(what, thread, None, None) == 0, os.strerror(ctypes.get_errno())

    def stop(thread):
        trace(0x4206, thread)  # PTRACE_SEIZE
        trace(0x4207, thread)  # PTRACE_INTERRUPT
        os.waitpid(thread, 0x40000000)  # __WALL

    go = lambda thread: trace(17, thread)  # PTRACE_DETACH
    older = proved(0)
    fc.wait(lambda: n.status()["proven"] == "1", "proven")
    time.sleep(0.1)
    before = threads()
    (shard,) = (t for t, name in before.items() if name == "shard-0\n")
    stop(shard)
    with socket.create_connection(("127.0.0.1", n.admin), 10) as c:
        c.sendall(b"STATUS\n")
        time.sleep(0.3)  # it waits for shard 0
        (asks,) = threads().keys() - before.keys()
        stop(asks)
        go(shard)
        newer = proved(4)
        go(asks)
        st = dict(f.split("=") for f in c.makefile().readline().split())
    assert (st["term"], st["proven"]) == ("0", "0"), st
    st = n.status()
    assert (st["term"], st["proven"], st["live"]) == ("4", "1", "2"), (st, older, newer)
    return n


def case_witnessed(work, auth):
    """With witnesses: only with the proof of every shard, and only when they name this node."""
    from test_witness_talk import Record, Witness

    record = Record()
    record.space, w = UUID.hex(), Witness(record)
    n = Standby(work, auth, "--replica-of", f"127.0.0.1:{free_ports(2)[0]}", "--replica-timeout-ms", "0", "--witness",
                f"127.0.0.1:{w.at}", shards=2)
    links = [n.connect(shard)[0] for shard in (0, 1)]
    ask = lambda: n.ask(f"PROMOTE 1 {UUID.hex()}")
    unproven = "NO unproven: no primary of this term proved this standby in this process"
    for shard, s in enumerate(links):
        assert n.status()["proven"] == "0" and ask() == unproven, shard
        s.sendall(frame(kind=PROVEN))
        assert pinged(s, 9)
    assert n.status()["proven"] == "1"
    why = "promote refused: the witnesses do not name this node primary at term 1\n"
    for record.space, record.term, record.primary in [(UUID.hex(), 1, 1), (UUID.hex(), 0, 0), (HISTORY.hex(), 1, 0)]:
        assert ask() == "OK"
        fc.wait(lambda: why in n.text(), n.text())
        time.sleep(0.2)
    assert n.status()["role"] == "s" and n.text().count(why) == 1, n.text()
    record.space = UUID.hex()
    assert ask() == "OK"
    fc.wait(lambda: n.status().get("role") == "p", n.text())
    return n


def case_signal(work, auth):
    """SIGUSR1 asks for the same. It waits for what its last run may have let its primary do, and not without a reason."""
    n = Standby(work, auth)
    n.connect()
    n.kill()
    kept = f"{work}/kept"
    shutil.copytree(f"{work}/d", kept)
    since = time.monotonic()
    n.start()
    started = time.monotonic() - since
    took = promoted(n)
    assert started + took > 0.9, (started, took)
    n.kill()
    shutil.rmtree(f"{work}/d")
    os.rename(kept, f"{work}/d")
    n.start()
    time.sleep(1.1)
    assert promoted(n, "SIGUSR1") < 0.8
    return n


def case_refused(work, auth):
    """No promotion with one good copy of the superblock, nor past the last term."""
    n = Standby(work, auth)
    n.connect()
    n.kill()
    store_term(f"{work}/d", 2**64 - 2)
    n.start()
    refused(n, f"promote: term {2**64 - 1} is not the one after this node's, {2**64 - 2}")
    n.kill()
    store_term(f"{work}/d", 4)
    n.start()
    with open(f"{work}/d/superblock.b", "r+b") as f:
        for at in (0, fc.SB_SPACING):
            f.seek(at)
            f.write(bytes(fc.SB_SLOT))
    refused(n, f"a superblock copy in {work}/d is missing or damaged, and a first lease block needs both (AD-2): if it is a "
               'standby whose role file reads "standby", restart it once as one to rewrite it; otherwise reseed it')
    n.kill()
    n.start()
    promoted(n)
    assert n.status()["term"] == "5"
    return n


def case_reused(work, auth):
    """No promotion with an ID that this node would give out again. It stays a standby that follows nobody."""
    n = Standby(work, auth)
    s, _ = n.connect()
    s.sendall(frame(record(1, CREATE, target=oid(1, (1 << 32) + 3)), first=1, last=1))  # in the first block there is
    acked(s, 1)
    refused(n, "promote: a replicated ID is in the fresh lease block")
    assert closed(s) and n.connect(term=0)[1] == (3, 0) and n.connect(term=1)[1] == (1, 0)
    assert n.status()["term"] == "0" and open(f"{work}/d/role").read().startswith("standby")
    n.kill()
    n.start()
    assert n.connect(term=0)[1] == (0, 2)
    return n


def case_counter(work, auth):
    """No promotion on IDs that somebody minted without lease blocks (AD-1)."""
    n = Standby(work, auth, "--checkpoint-s", "0.1")
    s, _ = n.connect()
    s.sendall(frame(record(1, CREATE, target=oid(1, 5)), first=1, last=1))
    acked(s, 1)
    was = n.text().count("checkpoint: ")
    fc.wait(lambda: n.text().count("checkpoint: ") > was + 1, "a checkpoint that holds it")
    refused(n, "this data directory minted IDs from its own counter (no lease blocks), so it never joins a lease authority, "
               "a replicated pair or a cluster (AD-1): start a new directory with lease blocks")
    assert pinged(s, 4), "nothing changed"
    return n


def case_unnamed(work, auth):
    """An empty standby that lost its history makes one when it is promoted, and keeps it."""
    n = Standby(work, auth)
    n.connect()
    n.kill()
    os.remove(f"{work}/d/history")
    n.start()
    promoted(n)
    new = open(f"{work}/d/history", "rb").read()
    assert new[:8] == b"SNCHIST1" and new[8:24] not in (HISTORY, bytes(16)), new
    return n


def case_adopt(work, auth):
    """A primary of a newer term is answered once that term is on disk and every shard has left the older one (AFR-R-60)."""
    n = Standby(work, auth, "--checkpoint-s", "0.05", shards=2)
    olds = [n.connect(i)[0] for i in (0, 1)]
    for term in (1, 2, 40, 2**64 - 2):
        for s in olds:
            s.sendall(frame(first=0, last=int(n.status()["term"]), kind=PROVEN))
        fc.wait(lambda: n.status()["proven"] == "1", "proven")
        s = n.dial()
        s.sendall(n.hello(term=term))
        assert n.answer(s) == (0, 1)
        assert stored_term(f"{work}/d") == term
        assert closed(olds[1]) and closed(olds[0])
        st = n.status()
        assert (st["term"], st["proven"], st["role"]) == (str(term), "0", "s"), st
        assert n.connect(1, term=term - 1)[1] == (3, 1)
        olds = [s, n.connect(1, term=term)[0]]
        assert pinged(olds[0], 5) and pinged(olds[1], 5)
    for was, term in ((0, 1), (1, 2), (2, 40), (40, 2**64 - 2)):
        assert n.text().count(f"snc: standby: adopted its primary's term {term} (was {was})\n") == 1, n.text()
    n.kill()
    n.start()
    assert n.status()["term"] == str(2**64 - 2)
    assert n.connect(term=40)[1] == (3, 1)
    return n


def main():
    names = sys.argv[2:] or [k[5:] for k in globals() if k.startswith("case_")]
    for name in names:
        case = globals()[f"case_{name}"]
        work = tempfile.mkdtemp(prefix="snc-link-")
        auth = witness_state.Authority(BUILD, work)
        try:
            n = fc.in_time(case, work, auth)
            assert n.proc.poll() is None, n.text()
            n.kill()
            print(f"{name}: {case.__doc__.splitlines()[0]}", flush=True)
        finally:
            auth.stop()
            while nodes:
                nodes.pop().kill()
            shutil.rmtree(work)


if __name__ == "__main__":
    main()
