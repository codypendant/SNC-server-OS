#!/usr/bin/env python3
"""Seeding a standby (docs/REPLICATION.md, SNCSEED4), with either side made of bytes: who gets a seed, what is in it, what
the node keeps for it, and what a standby makes of every bad one.

Usage: test_seed_link.py BUILD [CASE...]
"""
import contextlib
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

import test_fail_closed as fc
import test_primary_link as pl
import test_standby_link as sl
import witness_state
from ports import free_ports

BUILD = sys.argv[1]
MAGIC = b"SNCSEED4"
OPEN = pl.OPEN


class Header:
    names = "magic status files uuid seq next_lease term history authority".split()
    form = struct.Struct("<8sII16sQQQ16sQ")

    def __init__(self, b):
        self.__dict__.update(zip(self.names, self.form.unpack(b)))

    def packed(self, **k):
        return self.form.pack(*({**self.__dict__, **k}[n] for n in self.names))


def request(port, uuid, authority):
    s = socket.create_connection(("127.0.0.1", port), 5)
    s.settimeout(20)
    s.sendall(struct.pack("<8s16sQ", MAGIC, uuid, authority))
    return s, Header(pl.exactly(s, 80))


def files(s, n):
    """What follows a header: (name, size, bytes)."""
    all = []
    for _ in range(n):
        name, pad, size = struct.unpack("<IIQ", pl.exactly(s, 16))
        assert pad == 0
        all.append((pl.exactly(s, name), size, pl.exactly(s, size)))
    return all


def checkpoints(d):
    return sorted(int(n, 16) for n in os.listdir(f"{d}/ckpt") if len(n) == 16)


def held(p, seq):
    d = f"{p.dir}/ckpt/{seq:016x}"
    return {n.encode(): open(f"{d}/{n}", "rb").read() for n in os.listdir(d)}


def primary(work, auth, *flags):
    port = free_ports(1)[0]
    p = pl.Primary(work, auth, *pl.ALONE, "--seed-port", str(port), *flags)
    p.seeds = port
    p.uuid = bytes.fromhex(p.status()["uuid"])
    return p


def case_serve(work, auth):
    """A primary sends its last checkpoint as it is on its disk, and refuses other spaces and other authorities."""
    p = primary(work, auth)
    s, h = request(p.seeds, p.uuid, p.authority)
    history = open(f"{p.dir}/history", "rb").read()[8:24]
    sb = open(f"{p.dir}/superblock.a", "rb").read()
    assert (h.magic, h.status, h.uuid, h.term, h.history, h.authority) == (MAGIC, 0, p.uuid, 0, history, p.authority)
    assert struct.pack("<Q", h.next_lease) in sb and h.next_lease > 1, h.__dict__
    assert [h.seq] == checkpoints(p.dir)[-1:]
    sent = files(s, h.files)
    s.sendall(b"\1")
    part = f"{p.dir}/ckpt/{h.seq:016x}/s000.tmp"  # what an attempt that failed left
    open(part, "w").close()
    s, h = request(p.seeds, p.uuid, p.authority)
    assert h.files == len(sent)
    os.remove(part)
    sent = files(s, h.files)
    assert {n: b for n, _, b in sent} == held(p, h.seq) and len(sent) == h.files > 1
    s.sendall(b"\1")
    p.says(f"seed of checkpoint {h.seq} sent")
    for want, uuid, authority in [(1, bytes(15) + b"\1", p.authority), (1, bytes(15) + b"\1", 0), (4, p.uuid, 0),
                                  (4, bytes(16), p.authority + 1), (0, bytes(16), p.authority)]:
        s, h = request(p.seeds, uuid, authority)
        assert (h.status, h.files if want else 0) == (want, 0), (want, h.__dict__)
        if want:
            assert s.recv(1) == b""
        s.close()
    p.says(f"seed of checkpoint {h.seq} failed")
    s = socket.create_connection(("127.0.0.1", p.seeds), 5)
    s.sendall(b"SNCSEED3" + bytes(24))
    s.settimeout(5)
    assert sl.closed(s)
    if pl.rust():
        silent, since = socket.create_connection(("127.0.0.1", p.seeds), 5), time.monotonic()
        assert request(p.seeds, p.uuid, p.authority)[1].status == 0 and time.monotonic() - since < 3
        silent.close()
    return p


def case_from_standby(work, auth):
    """A standby sends one too, but only once a primary has shown it the same authority."""
    port = free_ports(1)[0]
    n = sl.Standby(work, auth, "--seed-port", str(port))
    assert request(port, sl.UUID, n.authority)[1].status == 3
    s, got = n.connect()
    assert got == (0, 1)
    s2, h = request(port, sl.UUID, n.authority)
    assert (h.status, h.history) == (0, sl.HISTORY)
    files(s2, h.files)
    s2.sendall(b"\1")
    sl.promoted(n)
    assert request(port, sl.UUID, n.authority)[1].term == 1
    return n


def case_first(work, auth):
    """A node is asked for its checkpoint from its first moment on: it sends none before it has one."""
    port, got = free_ports(1)[0], []

    def ask():
        while not got or got[-1][0]:
            with contextlib.suppress(OSError, AssertionError):
                s, h = request(port, bytes(16), int(auth.args[-1], 16))
                got.append((h.status, h.seq, h.files))
                s.close()

    asks = threading.Thread(target=ask)
    asks.start()
    p = pl.Primary(work, auth, *pl.ALONE, "--seed-port", str(port))
    asks.join(20)
    assert {g[0] for g in got[:-1]} <= {2, 3} and got[-1][0] == 0 < min(got[-1][1:]), got
    return p


def case_kept(work, auth):
    """Checkpoints go on while one is sent. That one stays, and so does the log from it on until a standby is past it."""
    p = primary(work, auth, "--replica-timeout-ms", "2000", "--checkpoint-s", "2")
    n = p.linked()

    def follow(want):
        """Writes until there is a checkpoint after that one."""
        while checkpoints(p.dir)[-1] <= want:
            s = p.ask(OPEN)
            assert n.answers(s)[0] == pl.OK

    follow(1)
    while True:
        seq, end = checkpoints(p.dir)[-1], pl.end_of_log(p)
        while checkpoints(p.dir)[-1] == seq:
            n.follow(0.05)
        s, h = request(p.seeds, p.uuid, p.authority)
        if h.seq == seq + 1:
            break
        s.close()  # too late for the one after it
    n.s.close()
    pl.fill(p, 70)  # into the next part of the log
    last = pl.end_of_log(p)
    n = p.fresh(next_lsn=last + 1, crc=pl.crc_of(p, last))  # and that standby has it
    p.shows(live="1")
    n.s.close()
    seq = checkpoints(p.dir)[-1]
    while checkpoints(p.dir)[-1] < max(seq, h.seq) + 3:
        assert pl.answered(p.ask(OPEN))[0] == pl.OK
    assert h.seq in checkpoints(p.dir) and len(checkpoints(p.dir)) < 4, (h.seq, checkpoints(p.dir))
    sent = files(s, h.files)
    assert {n: b for n, _, b in sent} == held(p, h.seq)
    s.sendall(b"\1")
    p.says(f"seed of checkpoint {h.seq} sent")
    fc.wait(lambda: h.seq not in checkpoints(p.dir), "it goes")

    # A standby made of it asks for the log from there, although a later seed was cut short.
    later = request(p.seeds, p.uuid, p.authority)
    later[0].close()
    while checkpoints(p.dir)[-1] < later[1].seq + 2:
        assert pl.answered(p.ask(OPEN))[0] == pl.OK
    n = p.fresh(next_lsn=end + 1)
    while (f := n.frame())[0] != pl.RECORDS:
        n.ack(end, f[1])
    assert f[1] == end + 1, f[:3]
    n.s.close()
    # Once it has that, nothing keeps it.
    last = pl.end_of_log(p)
    n = p.fresh(next_lsn=last + 1, crc=pl.crc_of(p, last))
    n.log = [(last, 0)]
    was = pl.segments(p)
    fc.wait(lambda: n.follow(0.1) or pl.segments(p)[0] > end + 1, f"the log goes: {was}")

    # It comes back with less than it had: the log stays from there while it is linked and goes on.
    pl.fill(p, 70)
    now = pl.end_of_log(p)
    crcs = [pl.crc_of(p, lsn) for lsn in (last, now)]
    n.s.close()
    seq = checkpoints(p.dir)[-1]
    fc.wait(lambda: checkpoints(p.dir)[-1] > seq, "one more")  # the next one is far off
    n = p.fresh(next_lsn=now + 1, crc=crcs[1])
    p.shows(live="1")
    n.s.close()
    n = p.fresh(next_lsn=last + 1, crc=crcs[0])
    seq = checkpoints(p.dir)[-1]
    at = got = last
    while checkpoints(p.dir)[-1] < seq + 2:
        time.sleep(0.01)
        at = min(at + 1, got)  # slowly
        n.ack(at)
        while not pl.waits(n.s):
            f = n.frame()
            got = f[2] if f[0] == pl.RECORDS else got
            n.ack(at, f[1] if f[0] == pl.PING else 0)
    assert pl.segments(p)[0] <= at + 1 < now, (pl.segments(p), at, now)

    # And also while it is away again.
    n.s.close()
    seq = checkpoints(p.dir)[-1]
    fc.wait(lambda: checkpoints(p.dir)[-1] >= seq + 2, "two more")
    n = p.fresh(next_lsn=at + 1)
    while (f := n.frame())[0] != pl.RECORDS:
        n.ack(at, f[1])
    assert f[1] == at + 1, f[:3]
    return p


def case_slow(work, auth):
    """A standby that has every record again and stores them slowly is not taken for a silent one."""
    p = primary(work, auth, "--replica-timeout-ms", "1000")
    n = p.linked()
    s = p.ask(OPEN)
    assert n.answers(s)[0] == pl.OK
    first = pl.end_of_log(p)
    pl.fill(p, 1)
    last = pl.end_of_log(p)
    crcs = [pl.crc_of(p, lsn) for lsn in (first, last)]
    n.s.close()
    n = p.fresh(next_lsn=last + 1, crc=crcs[1])
    p.shows(live="1")
    n.s.close()
    n = p.fresh(next_lsn=first + 1, crc=crcs[0])
    s = p.ask(OPEN)  # newer than all that a standby ever had
    at = got = first
    left = 24
    while left:
        n.ack(at)
        time.sleep(0.1)
        while not pl.waits(n.s):
            f = n.frame()
            got = f[2] if f[0] == pl.RECORDS else got
        at = min(at + 1, got)
        left -= got > last
    assert at < last, (at, last)
    return p


class Fetch:
    """A standby that is seeded by this test."""

    def __init__(self, work, auth, name="s", uuid=None, extra=(), env={}):
        self.dir, self.log = f"{work}/{name}", open(f"{work}/{name}.log", "a+")
        self.l = socket.socket()
        self.l.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.at, port, self.admin, link = free_ports(4)
        self.l.bind(("127.0.0.1", self.at))
        self.l.listen(4)
        self.l.settimeout(20)
        self.args = [f"{BUILD}/snc_server", "--shards", "1", "--port", str(port), "--admin-port", str(self.admin),
                     "--standby", str(link), "--data-dir", self.dir, "--seed-from", f"127.0.0.1:{self.at}", *auth.args,
                     *(["--space-uuid", uuid.hex()] if uuid else []), *extra]
        self.env = {**os.environ, **env}
        pl.nodes.append(self)
        self.start()

    def start(self):
        self.proc = subprocess.Popen(self.args, stdout=self.log, stderr=subprocess.STDOUT, env=self.env)

    def asked(self):
        s, _ = self.l.accept()
        s.settimeout(20)
        return s, struct.unpack("<8s16sQ", pl.exactly(s, 32))

    def text(self):
        return open(self.log.name).read()

    def kill(self):
        self.proc.kill()
        self.proc.wait()
        self.l.close()


def packed(all):
    return b"".join(struct.pack("<IIQ", len(n), 0, size) + n + b for n, size, b in all)


def case_fetch(work, auth):
    """What a standby makes of a seed: the files it was sent, or a refusal with its reason and nothing that starts."""
    p = primary(work, auth)
    s, good = request(p.seeds, p.uuid, p.authority)
    sent = files(s, good.files)
    s.sendall(b"\1")
    whole = packed(sent)
    sent.sort(key=lambda f: f[0].startswith(b"part"))  # C++ takes a part under any name
    name, size, data = sent[0]
    cut = "seed: transfer failed"
    bad = [
        (dict(status=1), b"", "seed: the primary is another space"),
        (dict(status=2), b"", "seed: the primary has no checkpoint yet"),
        (dict(status=4), b"", "seed: the primary names another lease authority (L1-E)"),
        (dict(magic=b"SNCSEED3"), whole, "seed: no answer from 127.0.0.1:{at}"),
        (dict(authority=0), whole, "seed: the primary names another lease authority (L1-E)"),
        (dict(authority=good.authority ^ 1), whole, "seed: the primary names another lease authority (L1-E)"),
        (dict(term=2**64 - 1), whole, "seed: the primary's term is not a valid one"),
        (dict(next_lease=2), whole, "seed: the primary minted IDs from its own counter (AD-1): not seeded from it"),
        (dict(next_lease=2**32), whole, "seed: the primary minted IDs from its own counter (AD-1): not seeded from it"),
        (dict(uuid=bytes(16 * [7])), whole, "seed: the primary is another space"),
        *([(dict(files=good.files + 1), whole + packed([(b".x", 0, b"")]), cut)] if pl.rust() else []),
        (dict(history=bytes(16)), whole, "seed: the primary sent no history (AFR-R-33)"),
        ({}, whole[:-1], cut), ({}, whole[:20], cut), ({}, b"", cut),
        (dict(files=0), b"", cut),
    ] + [({}, packed([(n, size, data)] + sent[1:]), cut)
         for n in (b"", b"../x", b".x", b"a/b", b"x" * 256)]

    def refused(i, f):
        k, body, why = bad[i]
        s, asked = f.asked()
        assert asked == (MAGIC, p.uuid, p.authority)
        try:
            s.sendall(good.packed(**k) + body)
            s.shutdown(socket.SHUT_WR)
        except OSError:
            pass  # it has read enough
        code = f.proc.wait(20)
        assert why.format(at=f.at) in f.text() and not os.path.exists(f"{f.dir}/superblock.a"), (i, code, why, f.text())
        assert "another space" not in why or not os.path.exists(f"{f.dir}/ckpt")
        codes[i] = code

    codes = {}
    for first in range(0, len(bad), 4):
        some = [threading.Thread(target=refused, args=(i, Fetch(work, auth, f"bad{i}", p.uuid)))
                for i in range(first, min(first + 4, len(bad)))]
        [t.start() for t in some]
        [t.join() for t in some]
    assert codes == {i: -6 if "history" in why else 1 for i, (_, _, why) in enumerate(bad)}, codes

    for at, why in [("nowhere", "seed_from takes host:port"), ("no.such.host.invalid:1", "seed: cannot resolve no.such"),
                    ("192.0.2.1:1", "seed: 192.0.2.1:1 is not loopback, and without --tls-dir every channel is loopback only\n")]:
        f = Fetch(work, auth, f"at{len(at)}", extra=["--seed-from", at, "--standby-host", "127.0.0.1"])
        assert f.proc.wait(20) == 1 and why in f.text(), (at, f.text())
    f = Fetch(work, auth, "new", p.uuid)  # it has not minted an ID yet
    s, _ = f.asked()
    s.sendall(good.packed(next_lease=1) + whole)
    assert pl.exactly(s, 1) == b"\1"

    # Not ready is asked again. What it got is then what it was sent, and it asks no more.
    f = Fetch(work, auth, "good")
    for _ in range(3):
        s, asked = f.asked()
        assert asked == (MAGIC, bytes(16), p.authority)
        s.sendall(good.packed(status=3, files=0))
    s, _ = f.asked()
    s.sendall(good.packed(term=5, next_lease=2**33) + whole)
    assert pl.exactly(s, 1) == b"\1"
    sb = open(f"{f.dir}/superblock.a", "rb").read()
    assert struct.pack("<Q", 2**33) in sb and struct.pack("<Q", good.authority) in open(f"{f.dir}/lease_authority", "rb").read()
    said = f"snc: seeded from 127.0.0.1:{f.at}: checkpoint {good.seq}, {good.files} files, "
    fc.wait(lambda: said in f.text(), f"{said}: {f.text()}")
    fc.wait(lambda: (fc.ask(f.admin, "HEALTH") or "").startswith("role=s"), f"it serves {f.text()}")
    st = dict(x.split("=") for x in fc.ask(f.admin, "STATUS").split())
    assert (bytes.fromhex(st["uuid"]), st["term"]) == (p.uuid, "5"), st
    f.proc.kill()
    f.proc.wait()
    f.start()
    fc.wait(lambda: (fc.ask(f.admin, "HEALTH") or "").startswith("role=s"), f"it serves {f.text()}")
    assert pl.waits(f.l)
    return p


def case_flipped(work, auth):
    """A byte of a seed that changed on the way is found before anything is served, and at every later start."""
    p = primary(work, auth, "--checkpoint-s", "0.2")
    assert pl.answered(p.ask(pl.CREATE, fc.ACCOUNT, args=pl.NEW))[0] == pl.OK

    def seed():
        s, h = request(p.seeds, p.uuid, p.authority)
        with s:
            return h, files(s, h.files)

    used = lambda data: len(data.rstrip(b"\0"))
    h, sent = fc.wait(lambda: (got := seed()) and any(n != b"manifest" and used(d) > 100 for n, _, d in got[1]) and got,
                      "a checkpoint with an account")
    for i, (name, size, data) in enumerate(sent):
        f = Fetch(work, auth, f"f{i}", p.uuid)
        s, _ = f.asked()
        at = used(data) - 9
        wrong = data[:at] + bytes([data[at] ^ 1]) + data[at + 1:]
        s.sendall(h.packed() + packed([*sent[:i], (name, size, wrong), *sent[i + 1:]]))
        if name == b"manifest":
            assert f.proc.wait(20) == 1 and "not started: seed: transfer failed" in f.text(), f.text()
            continue
        for times in (1, 2):
            code = f.proc.wait(20)
            assert code == -6 and f.text().count("checkpoint part differs from its manifest") == times, (code, f.text())
            f.start()
    return p


def case_busy(work, auth):
    """A checkpoint taken while writes go on holds some that are newer than the log it starts from."""
    p = primary(work, auth, "--checkpoint-s", "0.1")
    writes = threading.Thread(target=pl.fill, args=(p, 100))
    writes.start()
    for i in range(3):
        seq = checkpoints(p.dir)[-1]
        fc.wait(lambda: checkpoints(p.dir)[-1] > seq + 1, "two more")
        s, h = request(p.seeds, p.uuid, p.authority)
        sent = files(s, h.files)
        s.close()
        f = Fetch(work, auth, f"s{i}")
        s, _ = f.asked()
        s.sendall(h.packed() + packed(sent))
        assert pl.exactly(s, 1) == b"\1"
        fc.wait(lambda: (fc.ask(f.admin, "HEALTH") or "").startswith("role=s"), f"it serves {f.text()}")
    writes.join()
    return p


def case_half(work, auth):
    """A directory with data and no superblock is not seeded over, and one that was cut short says how to go on."""
    p = primary(work, auth)
    s, good = request(p.seeds, p.uuid, p.authority)
    whole = packed(files(s, good.files))
    f = Fetch(work, auth)
    s, _ = f.asked()
    s.sendall(good.packed() + whole[:-1])
    s.close()
    f.proc.wait(20)
    was = f.text()
    f.start()
    assert f.proc.wait(20) == 1
    assert f"seed_from: {f.dir} has data but no superblock; clear it first" in f.text()[len(was):], f.text()
    shutil.rmtree(f.dir)
    f.l.close()  # nobody listens for a while
    f.start()
    time.sleep(0.5)
    assert f.proc.poll() is None, f.text()
    f.l = socket.socket()
    f.l.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    f.l.bind(("127.0.0.1", f.at))
    f.l.listen(4)
    f.l.settimeout(20)
    s, _ = f.asked()
    s.sendall(good.packed(term=5, next_lease=2**33) + whole)
    assert pl.exactly(s, 1) == b"\1"
    sb = open(f"{f.dir}/superblock.a", "rb").read()
    assert struct.pack("<Q", 2**33) in sb and struct.pack("<Q", good.authority) in open(f"{f.dir}/lease_authority", "rb").read()
    return p


def case_disk(work, auth):
    """A node whose disk refuses a part of its seed ends and says which call, and nothing starts from what is there."""
    p = primary(work, auth)
    s, good = request(p.seeds, p.uuid, p.authority)
    whole = packed(files(s, good.files))
    lib, here = f"{work}/fail_files.so", os.path.dirname(os.path.abspath(__file__))
    subprocess.run(["cc", "-shared", "-fPIC", "-o", lib, f"{here}/fail_files.c", "-ldl"], check=True)
    for call, why in [("open", "seed: cannot create"), ("write", "seed: write failed"), ("sync", "seed: fsync failed")]:
        f = Fetch(work, auth, call, env={"LD_PRELOAD": lib, "DATA": f"{work}/{call}", "ARMED": work, "FAIL": f"{call} /ckpt/"})
        s, _ = f.asked()
        try:
            s.sendall(good.packed() + whole)
        except OSError:
            pass  # it has ended
        assert f.proc.wait(20) == -6 and why in f.text() and f"failed {call} /ckpt/" in f.text(), (call, f.text())
        assert not os.path.exists(f"{f.dir}/superblock.a")
        s.close()
    return p


def case_nobody(work, auth):
    """A node waits a minute for a primary that starts, and as long for one that is not ready. A taken port for seeds ends it."""
    p = primary(work, auth)
    s, good = request(p.seeds, p.uuid, p.authority)
    s.close()
    began = time.time()
    f, g = Fetch(work, auth, "f"), Fetch(work, auth, "g")
    f.l.close()
    asked = 0
    while g.proc.poll() is None:
        if not pl.waits(g.l, 0.1):
            s, _ = g.asked()
            s.sendall(good.packed(status=3, files=0))
            s.close()
            asked += 1
    f.proc.wait(20)
    assert asked == 300 and 59 < time.time() - began < 80, (asked, time.time() - began)
    for n in (f, g):
        assert n.proc.returncode == 1, n.text()
        assert f"seed: cannot connect to 127.0.0.1:{n.at} (or it never served a seed)" in n.text(), n.text()
        assert not os.path.exists(f"{n.dir}/superblock.a")
    p.kill()
    with socket.create_server(("127.0.0.1", p.seeds)):
        r = subprocess.run([*p.args, *pl.ALONE, "--replica-of", f"127.0.0.1:{p.at}", "--seed-port", str(p.seeds)],
                           capture_output=True, text=True, timeout=20)
    assert r.returncode == 1 and f"cannot listen for seeds on 127.0.0.1:{p.seeds}" in r.stderr, r
    p.start(*pl.ALONE)
    return p


def main():
    names = sys.argv[2:] or [k[5:] for k in globals() if k.startswith("case_")]
    for name in names:
        case = globals()[f"case_{name}"]
        work = tempfile.mkdtemp(prefix="snc-seed-")
        auth = witness_state.Authority(BUILD, work)
        try:
            n = fc.in_time(case, work, auth)
            assert n.proc.poll() is None, n.text()
            print(f"{name}: {case.__doc__.splitlines()[0]}", flush=True)
        finally:
            for all in (pl.nodes, sl.nodes):
                while all:
                    all.pop().kill()
            auth.stop()
            shutil.rmtree(work)


if __name__ == "__main__":
    main()
