#!/usr/bin/env python3
"""A primary between witnesses and a standby that are made of bytes: what it tells the witnesses, in which order, and what
its clients get meanwhile (docs/SYNC_READINESS.md, docs/AFR_PRIMARY_LEASE_DESIGN.md 5, docs/AFR_EMPTY_PRIMARY.md 6.1).

Usage: test_witness_talk.py BUILD [CASE...]
"""
import mmap
import os
import re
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
import test_primary_link as pl
import test_standby_link as sl
import witness_state
from ports import free_ports
from test_standby_link import oid, slot

BUILD = sys.argv[1]
RUST = os.path.basename(os.path.realpath(f"{BUILD}/snc_server")) == "snc_rs_server"
OK, BAD_ARGS, STANDBY, STALE, REPLAYED_OLD, NOT_OWNER, FENCED = 0, 4, 11, 12, 13, 14, 17
EXEC, CREATE, DELETE, OPEN, INDEX = pl.EXEC, pl.CREATE, pl.DELETE, pl.OPEN, 6
LOOKUP = struct.pack("<Q", 8) + b"e"


class Witness:
    """Answers each line as `says` tells it; None: not at all."""

    def __init__(self, says):
        self.says, self.asked = says, []
        self.l = socket.socket()
        self.l.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.at = free_ports(1)[0]
        self.l.bind(("127.0.0.1", self.at))
        self.l.listen(16)
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try:
                s, _ = self.l.accept()
            except OSError:
                return
            threading.Thread(target=self.one, args=(s,), daemon=True).start()

    def one(self, s):
        with s:
            line = b""
            while not line.endswith(b"\n"):
                more = s.recv(200)
                if not more:
                    return
                line += more
            line = line.decode().strip()
            answer = self.says(line)
            self.asked.append((time.monotonic(), line))
            if answer is not None:
                s.sendall(f"{answer}\n".encode())

    def lines(self):
        return [l for _, l in self.asked]


class Record:
    """What a witness group holds of one pair, and the answers it gives."""

    def __init__(self):
        self.version, self.space, self.term, self.primary, self.not_ready = 5, None, 0, 0, True
        self.lose, self.instead = set(), {}
        self.lock = threading.Lock()

    def __call__(self, line):
        verb, space, *rest = line.split()
        with self.lock:
            if verb in self.instead:
                return self.instead[verb]
            if verb == "SLOT":
                return self.slot()
            if self.space is None:
                return "NO not learned yet"
            if int(rest[0]) != self.term:
                return f"NO term {rest[0]} was replaced by {self.term}"
            after = int(rest[1].removeprefix("after="))
            if verb == "NOTREADY" and not self.not_ready and after < self.version:
                return f"NO ready since v={self.version}"
            if verb == "NOTREADY":
                self.version, self.not_ready = self.version + 1, True
            elif self.not_ready and after == self.version:
                self.version, self.not_ready = self.version + 1, False
            elif self.not_ready:
                return f"NO not ready since v={self.version}"
            return None if verb in self.lose else f"OK v={self.version}"

    def slot(self, slot=0, ends="127.0.0.1:1 127.0.0.1:2"):
        return f"SLOT {self.version} {self.space or '-'} {self.term} {self.primary} {int(self.not_ready)} {slot} {ends}"


def primary(work, auth, record, *flags, witnesses=1, shards=1, learned=True):
    all = [Witness(record) for _ in range(witnesses)] if callable(record) else [Witness(r) for r in record]
    p = pl.Primary(work, auth, "--witness", ",".join(f"127.0.0.1:{w.at}" for w in all), "--replica-timeout-ms", "700",
                   *flags, shards=shards)
    p.witnesses, p.w = all, all[0]
    p.uuid = p.status()["uuid"]
    if learned:
        record.space = p.uuid
        prints(p, r"recorded NOT READY \(this primary started\) at v=\d+")
    return p


def prints(p, line, times=1):
    fc.wait(lambda: len(re.findall(f"^witness: {line}$", p.text(), re.M)) >= times, f"{times} times {line}: {p.text()}")


def once(p, *a, **k):
    return pl.answered(p.ask(*a, **k))


def keeps(p, *links):
    """Has these standbys follow the stream by themselves until the returned function is called."""
    end = threading.Event()

    def run(n):
        while not end.is_set():
            n.follow(0.05)

    all = [threading.Thread(target=run, args=(n,)) for n in links]
    [t.start() for t in all]

    def stop():
        end.set()
        [t.join() for t in all]
    return stop


def case_unnamed(work, auth):
    """Until the witnesses name it, no client gets anything from it, whatever it asks for (ED-7)."""
    r = Record()
    p = primary(work, auth, r, shards=2, learned=False)
    st = p.status()
    assert (st["role"], st["min_copies"], st["achievable"], st["reduced"]) == ("p", "2", "wait", "1"), st
    stop = keeps(p, p.linked(0), p.linked(1))
    p.shows(live="2")
    prints(p, re.escape("this primary is not on record yet (NO not learned yet); no client is answered until it is"))
    some, session = os.urandom(16), struct.pack("<16sQ", os.urandom(16), 1)
    asks = {
        "read": (EXEC, fc.OP_GET_BALANCE, some), "write": (EXEC, fc.OP_DEPOSIT, some, pl.DEPOSIT),
        "unknown op": (EXEC, 999, some), "delete": (DELETE, 0, some), "create": (CREATE, fc.ACCOUNT, bytes(16), pl.NEW),
        "near": (CREATE, fc.ACCOUNT, some, pl.NEW), "no type": (CREATE, 999, bytes(16), pl.NEW), "open": (OPEN,),
        "look up": (INDEX, 1, bytes(16), LOOKUP), "no index": (INDEX, 9, bytes(16), LOOKUP),
        "bad look up": (INDEX, 1, bytes(16), b"x"), "topology": (4,),
        "numbered write": (EXEC, fc.OP_DEPOSIT, some, session + pl.DEPOSIT, 0, 4),
        "numbered create": (CREATE, fc.ACCOUNT, bytes(16), session + pl.NEW, 0, 4),
        "numbered near": (CREATE, fc.ACCOUNT, some, session + pl.NEW, 0, 4),
    }
    for name, (kind, *rest) in asks.items():
        op, target, args, _, flags = (*rest, *(0, bytes(16), b"", 0, 0)[len(rest):])
        got = [once(p, kind, op, target, args, shard=s, flags=flags)[:2] for s in (0, 1)]
        here = target if kind in (EXEC, DELETE) else bytes(16)
        want = {"topology": [{(OK, bytes(16))}], "bad look up": [{(BAD_ARGS, bytes(16))}]}.get(name, [{(STALE, here)}])
        if name == "numbered write":  # on the other shard it never gets as far
            want = [{(STALE, here), (NOT_OWNER, here)}]
        assert set(got) in want, (name, got)
    assert not any(l.startswith("READY") for l in p.w.lines())
    # Another node is the primary there: still nobody.
    r.space, r.primary = p.uuid, 1
    time.sleep(0.4)
    assert once(p, OPEN)[0] == STALE and p.status()["achievable"] == "wait"
    r.primary = 0
    assert p.text().count("is not on record yet") == 1, p.text()
    prints(p, r"recorded NOT READY \(this primary started\) at v=\d+")
    assert once(p, OPEN)[0] == OK
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    p.shows(achievable="ha", reduced="0")
    lines = p.w.lines()
    assert lines[0] == f"NOTREADY {p.uuid} 0 after=0" and f"SLOT {p.uuid} 127.0.0.1:{p.admin}" in lines, lines
    base = [l for l in lines if l.startswith("NOTREADY")][-1]
    assert lines[-1] == f"READY {p.uuid} 0 after={r.version - 1}", (base, lines)
    stop()
    return p


def here(shard):
    """An ID of that shard of two."""
    return next(o for i in range(1, 99) if slot(o := oid(i)) % 2 == shard)


def frames(kind, op, target, args, n, flags=0):
    return (struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, 1, target, 0) + args) * n


def told(p, all, n, shard=0):
    """The statuses of `n` requests sent at once."""
    with socket.create_connection(("127.0.0.1", p.port + shard), 5) as s:
        s.settimeout(20)
        s.sendall(all)
        return [pl.answered(s)[0] for _ in range(n)]


def case_budget(work, auth):
    """Nobody has named it, and it has no room to ask its other shard: E_OVERLOADED there, and for its own objects E_STALE."""
    p = primary(work, auth, Record(), "--pending-budget", "1", shards=2, learned=False)
    for kind, op, args in (EXEC, fc.OP_GET_BALANCE, b""), (EXEC, fc.OP_DEPOSIT, pl.DEPOSIT), (DELETE, 0, b""):
        far, own = (told(p, frames(kind, op, here(s), args, 200), 200) for s in (1, 0))
        assert set(far) == {STALE, pl.OVERLOADED} and set(own) == {STALE}, (kind, op, far, own)
    return p


def case_elsewhere(work, auth):
    """Nobody has named it: a numbered request for a slot of another group is E_STALE, and E_MOVED without a number."""
    links = free_ports(2, span=2)
    p = primary(work, auth, Record(), "--cluster", ",".join(f"127.0.0.1:{n}:2" for n in links), "--group", "0", "--member",
                "0", "--links-generation-file", f"{work}/gen", shards=2, learned=False)
    number = oid(1) + struct.pack("<Q", 1)
    seen = set()
    for n in range(1, 65):
        o = oid(n)
        says = [told(p, frames(EXEC, op, o, args, 1), 1)[0]
                for op, args in ((fc.OP_GET_BALANCE, b""), (fc.OP_DEPOSIT, pl.DEPOSIT))]
        says += [told(p, frames(k, op, o, b"" if k == DELETE else pl.NEW, 1), 1)[0]
                 for k, op in ((DELETE, 0), (CREATE, fc.ACCOUNT))]
        assert says in ([STALE] * 4, [fc.E_MOVED] * 4), says
        numbered = [told(p, frames(k, op, o, number + args, 1, 4), 1)[0]
                    for k, op, args in ((EXEC, fc.OP_DEPOSIT, pl.DEPOSIT), (CREATE, fc.ACCOUNT, pl.NEW))]
        seen.add((says[0], *numbered))
    assert seen == {(says, n, STALE) for says in (STALE, fc.E_MOVED) for n in (STALE, NOT_OWNER)}, seen
    return p


def case_crowded(work, auth):
    """A shard with more follow-ups than it takes requests beside says E_OVERLOADED, and E_STALE once nobody lets it serve."""
    r = Record()
    p = primary(work, auth, r, "--replica-timeout-ms", "3000", shards=4)
    links = [p.linked(s) for s in range(4)]
    stop = [keeps(p, n) for n in links]

    def own(shard):
        while slot(id := once(p, CREATE, fc.ACCOUNT, args=pl.NEW, shard=shard)[1]) % 4 != shard:
            pass
        return id

    froms, to = {shard: [own(shard) for _ in range(10)] for shard in (0, 2, 3)}, own(1)
    number = once(p, OPEN, shard=1)[1] + struct.pack("<Q", 1)
    stop[1]()  # from here on it holds no more, but its pings are answered
    mute = threading.Event()

    def pings():
        while not mute.is_set():
            if not pl.waits(links[1].s, 0.05) and (f := links[1].frame())[0] == pl.PING:
                links[1].ack(links[1].log[-1][0], f[1])

    answers = threading.Thread(target=pings)
    answers.start()
    for shard, all in froms.items():
        pay = b"".join(frames(EXEC, fc.OP_TRANSFER, f, to + pl.DEPOSIT, 60) for f in all)
        assert told(p, pay, 600, shard) == [OK] * 600
    asks = {"deposit": (EXEC, fc.OP_DEPOSIT, to, pl.DEPOSIT, 1), "delete": (DELETE, 0, to, b"", 1),
            "create": (CREATE, fc.ACCOUNT, bytes(16), pl.NEW, 1), "near": (CREATE, fc.ACCOUNT, to, pl.NEW, 1),
            "numbered": (EXEC, fc.OP_DEPOSIT, to, number + pl.DEPOSIT, 1, 4),
            "numbered create": (CREATE, fc.ACCOUNT, bytes(16), number + pl.NEW, 1, 4)}
    got = lambda: {name: told(p, frames(*a), 1, 1)[0] for name, a in asks.items()}
    assert set((now := got()).values()) == {pl.OVERLOADED}, now
    r.instead = {"NOTREADY": None}
    mute.set()
    answers.join()
    fc.wait(lambda: got()["deposit"] != pl.OVERLOADED, "the leave ends")
    assert set((now := got()).values()) == {STALE}, now
    assert told(p, frames(*asks["deposit"]), 1) == [pl.OVERLOADED]
    [stop[s]() for s in (0, 2, 3)]
    return p


def case_promoted(work, auth):
    """A promotion counts as named at once, and is NOT READY: that is asked for again, and READY only after its answer."""
    r = Record()
    w, at = Witness(r), free_ports(1)[0]
    n = sl.Standby(work, auth, "--replica-of", f"127.0.0.1:{at}", "--replica-timeout-ms", "700", "--witness",
                   f"127.0.0.1:{w.at}")
    s, _ = n.connect()
    s.sendall(sl.frame(kind=sl.PROVEN))
    fc.wait(lambda: n.status()["proven"] == "1", "proven")
    r.space, r.term, r.instead = sl.UUID.hex(), 1, {"NOTREADY": None}
    with socket.create_server(("127.0.0.1", at)) as port:
        port.settimeout(10)
        assert n.ask(f"PROMOTE 1 {sl.UUID.hex()}") == "OK"
        link = pl.Link(n, 0, port.accept()[0], b"")
        link.s.settimeout(10)
        pl.exactly(link.s, 64)
        link.answer()
        stop = keeps(n, link)
        read = lambda: fc.request(n.port, EXEC, fc.OP_GET_BALANCE, sl.oid(1))[0]
        fc.wait(lambda: read() == fc.E_NOT_FOUND, f"it serves\n{n.text()}")
        time.sleep(1.5)  # its standby has everything, and lets it serve
        asked = [l for l in w.lines() if not l.startswith("SLOT")]
        assert asked and set(asked) == {f"NOTREADY {sl.UUID.hex()} 1 after=0"}, asked
        r.instead = {}
        prints(n, r"recorded NOT READY \(this primary was promoted\) at v=\d+")
        prints(n, r"standby back in sync \(READY after v=\d+\)")
        stop()
        assert w.lines()[-1] == f"READY {sl.UUID.hex()} 1 after={r.version - 1}", w.lines()
    return n


def case_lease(work, auth):
    """Ready, it serves while its standby lets it. Then nobody, until NOT READY is on record: reads again, no write."""
    r = Record()
    p = primary(work, auth, r)
    n = p.linked()
    stop = keeps(p, n)
    status, id, _ = once(p, CREATE, fc.ACCOUNT, args=pl.NEW)
    assert status == OK
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    asked = len(p.w.asked)
    time.sleep(0.5)
    assert len(p.w.asked) == asked, "it goes on asking"
    r.instead = {"NOTREADY": None}
    stop()
    since = time.monotonic()
    while (got := once(p, EXEC, fc.OP_GET_BALANCE, id)[0]) == OK:
        assert time.monotonic() - since < 1.2
    assert got == STALE and time.monotonic() - since > 0.6, (got, time.monotonic() - since)
    fc.wait(lambda: any(l.startswith("NOTREADY") for l in p.w.lines()[asked:]), "it asks")
    p.shows(live="0", blocked="1", degraded="0", achievable="wait", reduced="1")
    assert once(p, EXEC, fc.OP_GET_BALANCE, id)[0] == STALE
    waiting = p.ask(EXEC, fc.OP_DEPOSIT, id, pl.DEPOSIT)
    assert pl.answered(waiting)[0] == STALE
    r.instead = {}
    prints(p, "NOT READY recorded; writes wait for the standby")
    fc.wait(lambda: p.w.lines()[-1].startswith("NOTREADY"), "asked")
    waiting = p.ask(EXEC, fc.OP_DEPOSIT, id, pl.DEPOSIT)
    assert pl.waits(waiting, 1.5), "an OK without the standby"
    st = p.status()
    assert (st["achievable"], st["blocked"], st["degraded"]) == ("wait", "1", "0"), st
    n = p.fresh(next_lsn=n.log[-1][0] + 1, crc=n.log[-1][1])
    stop = keeps(p, n)
    assert pl.answered(waiting)[0] == OK
    prints(p, r"standby back in sync \(READY after v=\d+\)", 2)
    assert once(p, EXEC, fc.OP_GET_BALANCE, id)[0] == OK
    stop()
    return p


def case_unheard(work, auth):
    """It says why it is not on record: no witness answered."""
    r = Record()
    r.instead = {"NOTREADY": None}
    p = primary(work, auth, r, learned=False)
    prints(p, re.escape("this primary is not on record yet (no answer); no client is answered until it is"))
    return p


def case_lapsed(work, auth):
    """A numbered request that is refused while nobody lets it serve: a later one on that connection must not run, or the
    first, sent again, reads as one that ran."""
    r = Record()
    p = primary(work, auth, r)
    n = p.linked()
    stop = keeps(p, n)
    _, id, _ = once(p, CREATE, fc.ACCOUNT, args=pl.NEW)
    session = once(p, OPEN)[1]
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    r.instead = {"NOTREADY": None}
    stop()
    now = lambda: time.clock_gettime_ns(time.CLOCK_BOOTTIME)
    while pl.waits(n.s, 0.1) or (f := n.frame())[0] != pl.PING or f[1] < now() - 5 * 10**7:
        pass
    time.sleep(0.6)
    n.ack(n.log[-1][0], f[1])
    end, since = f[1] + 9 * 10**8, now()  # from when it asked, however late the answer
    while (got := fc.request(p.port, EXEC, fc.OP_GET_BALANCE, id)[0]) == OK:
        assert since < end + 5 * 10**7, f"it still serves {(since - end) / 1e6} ms after its leave"
        since = now()
    assert got == STALE and now() >= end, (got, (now() - end) / 1e6)
    first, second = (session + struct.pack("<Q", i) + pl.DEPOSIT for i in (1, 2))
    s = p.ask(EXEC, fc.OP_DEPOSIT, id, first, flags=4)
    assert pl.answered(s)[0] == STALE
    r.instead = {}
    prints(p, "NOT READY recorded; writes wait for the standby")
    n = p.fresh(next_lsn=n.log[-1][0] + 1, crc=n.log[-1][1])
    stop = keeps(p, n)
    fc.wait(lambda: once(p, EXEC, fc.OP_GET_BALANCE, id)[0] == OK, "it serves again")
    s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(second), EXEC, 4, 0, fc.OP_DEPOSIT, 0, 2, id, 0) + second)
    ran = s.recv(1) != b""
    again = pl.answered(p.ask(EXEC, fc.OP_DEPOSIT, id, first, flags=4))[0]
    assert (ran, again) == (False, OK), (ran, again)
    stop()
    return p


def case_between(work, auth):
    """The leave ends at any moment of a request, also right after the server looked whether it has one: that request runs,
    or it is refused and no later one of its connection runs."""
    lib, jump = f"{work}/clock.so", f"{work}/jump"
    subprocess.run(["cc", "-shared", "-fPIC", "-o", lib, f"{os.path.dirname(__file__)}/clock_jump.c", "-ldl"], check=True)
    with open(jump, "w+b") as f:
        f.write(bytes(8))
        f.flush()
        left = mmap.mmap(f.fileno(), 8)
    os.environ.update(LD_PRELOAD=lib, JUMP=jump)
    try:
        p = primary(work, auth, Record(), "--replica-timeout-ms", "60000")  # above the jumps
    finally:
        del os.environ["LD_PRELOAD"], os.environ["JUMP"]
    n = p.linked()
    stop = keeps(p, n)
    _, id, _ = once(p, CREATE, fc.ACCOUNT, args=pl.NEW)
    session = once(p, OPEN)[1]
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    body = lambda i: session + struct.pack("<Q", i) + pl.DEPOSIT
    frame = lambda i: struct.pack("<IBBHIIQ16sQ", 48 + len(body(i)), EXEC, 4, 0, fc.OP_DEPOSIT, 0, i, id, 0) + body(i)
    seq, refused = 1, 0
    for turn in range(120):
        fc.wait(lambda: once(p, EXEC, fc.OP_GET_BALANCE, id)[0] == OK, "it serves again")
        with socket.create_connection(("127.0.0.1", p.port), 5) as s:
            s.settimeout(10)
            left[:] = struct.pack("<q", 1 + turn % 12)
            s.sendall(frame(seq))
            got = pl.answered(s)[0]
            assert got in (OK, STALE), got
            left[:] = bytes(8)
            if got == STALE:
                refused += 1
                fc.wait(lambda: once(p, EXEC, fc.OP_GET_BALANCE, id)[0] == OK, "it serves again")
                s.sendall(frame(seq + 1))
                ran = s.recv(1) != b""
                again = once(p, EXEC, fc.OP_DEPOSIT, id, body(seq), flags=4)[0]
                assert (ran, again) == (False, OK), (turn, ran, again)
        seq += 2
    print(f"{refused} of 120 refused")
    assert refused > 10
    stop()
    return p


def case_short(work, auth):
    """It is ready only while its standby holds all that its own disk does, and lets it serve."""
    r = Record()
    p = primary(work, auth, r, "--replica-timeout-ms", "3000")
    ready = lambda: [l for l in p.w.lines() if l.startswith("READY")]
    n = p.linked()
    s = p.ask(OPEN)
    last = pl.end_of_log(p)
    n.until(last, ack=False)  # its pings are answered
    for _ in range(3):
        kind, at, _, _ = n.frame()
        assert kind == pl.PING
        n.ack(0, at)
    assert pl.waits(s) and not ready(), ready()
    n.s.close()
    time.sleep(1)
    tail = n.log[-1][1]
    n = p.fresh(next_lsn=last + 1, crc=tail)
    while pl.waits(s, 2):  # nobody answers its pings here: on a slow machine it may dial once more
        n = p.fresh(next_lsn=last + 1, crc=tail)
    assert pl.answered(s)[0] == OK
    time.sleep(0.4)
    assert not ready(), ready()
    stop = keeps(p, n)
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    stop()
    return p


def case_proves(work, auth):
    """It tells its standby once that this one lacks nothing, up to which record and in which term, and not before."""
    r = Record()
    p = primary(work, auth, r, "--replica-timeout-ms", "3000")
    n, s = p.linked(), p.ask(OPEN)
    last = pl.end_of_log(p)
    n.until(last, ack=False)
    said, end, held = [], time.monotonic() + 3, False
    while time.monotonic() < end:
        if pl.waits(n.s, 0.1):
            continue
        kind, *what, _ = n.frame()
        if kind != pl.PING:
            assert held, "what it is told before its acknowledgement"
            said.append((kind, *what))
            continue
        held = held or time.monotonic() > end - 2
        n.ack(last if held else 0, what[0])
    assert pl.answered(s)[0] == OK and said == [(3, last, 0)], (said, last)
    return p


def case_answers(work, auth):
    """Each answer that the witnesses can give, the lost ones too, and what it asks next."""
    r = Record()
    p = primary(work, auth, r)
    r.lose = {"READY"}
    stop = keeps(p, p.linked())
    fc.wait(lambda: sum(l.startswith("READY") for l in p.w.lines()) >= 2, "it asks again")
    ready = [l for l in p.w.lines() if l.startswith("READY")]
    assert len(set(ready)) == 1, ready  # the same: it may have been chosen
    base = int(ready[0].split("=")[1])
    # A NOT READY that somebody else had chosen: it needs one of its own.
    with r.lock:
        r.lose, r.version, r.not_ready = set(), r.version + 3, True
    prints(p, rf"READY after v={base} refused \(NO not ready since v=\d+\); NOT READY again first")
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    lines = p.w.lines()
    assert lines[-2].startswith("NOTREADY") and lines[-1].startswith("READY"), lines[-4:]
    assert int(lines[-1].split("=")[1]) == r.version - 1
    # A version that it had: no base, no leave.
    r.instead = {"NOTREADY": f"OK v={r.version - 1}", "READY": "OK v=1"}
    stop()
    prints(p, rf"NOTREADY answered with v={r.version - 1}, not above v={r.version - 1}; asking again", 2)
    time.sleep(1)  # and no standby lets it any more
    assert once(p, OPEN)[0] == STALE
    # They were READY since a version that it does not know.
    r.instead = {"NOTREADY": "NO ready since v=77"}
    fc.wait(lambda: p.w.lines()[-1].endswith("after=77"), "it names that one")
    prints(p, re.escape("refused (NO ready since v=77); durable writes wait"))
    return p


def case_away(work, auth):
    """While its standby is away it acknowledges nothing for as long as that takes, and rests."""
    p = primary(work, auth, Record(), shards=2)
    fc.wait(lambda: "blocked=2" in fc.ask(p.admin, "STATUS"), "both shards wait")
    used = lambda: sum(int(t) for t in open(f"/proc/{p.proc.pid}/stat").read().split()[13:15]) / os.sysconf("SC_CLK_TCK")
    was = used()
    time.sleep(2)
    assert used() - was < 0.5, used() - was
    assert all("blocked=2" in fc.ask(p.admin, verb) for verb in ("STATUS", "RESOURCES"))
    return p


def case_stopped(work, auth):
    """Stopped past its lease, by which time another may lead, it goes on with no answer that the lease would allow."""
    r = Record()
    p = primary(work, auth, r)
    stop = keeps(p, p.linked())
    status, id, _ = once(p, CREATE, fc.ACCOUNT, args=pl.NEW)
    assert status == OK
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    r.instead = {"NOTREADY": None}
    assert once(p, EXEC, fc.OP_GET_BALANCE, id)[0] == OK
    p.proc.send_signal(signal.SIGSTOP)
    time.sleep(0.2)
    late = [p.ask(EXEC, fc.OP_GET_BALANCE, id) for _ in range(20)]
    time.sleep(1.2)
    stop()  # what it acknowledged meanwhile lies there
    p.proc.send_signal(signal.SIGCONT)
    assert {pl.answered(a)[0] for a in late} == {STALE}
    return p


def case_late(work, auth):
    """A NOT READY that nobody waits for any more is chosen last: the group is READY all the same."""
    r = Record()
    p = primary(work, auth, r)
    n = p.linked()
    stop = keeps(p, n)
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    r.instead, asked = {"NOTREADY": None}, len(p.w.asked)
    stop()
    n.s.close()
    fc.wait(lambda: any(l.startswith("NOTREADY") for l in p.w.lines()[asked:]), "it asks")
    late = next(l for l in p.w.lines()[asked:] if l.startswith("NOTREADY"))
    stop = keeps(p, p.fresh(next_lsn=n.log[-1][0] + 1 if n.log else 1, crc=n.log[-1][1] if n.log else 0))
    p.shows(live="1")
    r.instead = {}
    prints(p, r"standby back in sync \(READY after v=\d+\)", 2)
    r(late)
    time.sleep(1)
    assert not r.not_ready
    stop()
    return p


def case_regressed(work, auth):
    """A standby that comes back with less: NOT READY before anything else, and READY once it has all."""
    r = Record()
    p = primary(work, auth, r)
    n = p.linked()
    stop = keeps(p, n)
    assert once(p, OPEN)[0] == OK and once(p, OPEN)[0] == OK
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    stop()
    n.s.close()
    n = p.fresh()
    prints(p, r"recorded NOT READY \(the standby lost acknowledged records\) at v=\d+")
    assert r.not_ready
    stop = keeps(p, n)
    prints(p, r"standby back in sync \(READY after v=\d+\)", 2)
    assert not r.not_ready
    stop()
    return p


def case_one_of_two(work, auth):
    """One shard whose standby is behind, away or lost something is enough."""
    r = Record()
    p = primary(work, auth, r, "--replica-timeout-ms", "3000", shards=2)
    stop, n = keeps(p, p.linked(0)), p.linked(1)
    s = p.ask(OPEN, shard=1)
    last = pl.end_of_log(p, 1)
    n.until(last, ack=False)
    for _ in range(3):
        kind, at, _, _ = n.frame()
        assert kind == pl.PING
        n.ack(0, at)
    assert pl.waits(s) and not [l for l in p.w.lines() if l.startswith("READY")]
    n.ack(last)
    assert pl.answered(s)[0] == OK
    also = keeps(p, n)
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    also()
    n.s.close()
    n = p.fresh(shard=1)
    prints(p, r"recorded NOT READY \(the standby lost acknowledged records\) at v=\d+")
    also = keeps(p, n)
    prints(p, r"standby back in sync \(READY after v=\d+\)", 2)
    also()
    n.s.close()
    prints(p, "NOT READY recorded; writes wait for the standby")
    stop()
    return p


def case_seed(work, auth):
    """A seed waits for NOT READY; a standby that has only a part of it is never promoted."""
    r, port = Record(), free_ports(1)[0]
    p = primary(work, auth, r, "--seed-port", str(port), "--checkpoint-s", "0.2")
    stop = keeps(p, p.linked())
    assert once(p, OPEN)[0] == OK
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    fc.wait(lambda: "checkpoint:" in p.text(), "a checkpoint")

    def seed():
        s = socket.create_connection(("127.0.0.1", port), 5)
        s.settimeout(10)
        s.sendall(struct.pack("<8s16sQ", b"SNCSEED4", bytes(16), p.authority))
        why, = struct.unpack_from("<I", pl.exactly(s, 80), 8)
        return s, why

    r.instead = {"NOTREADY": None}
    assert [seed()[1] for _ in range(3)] == [3] * 3 and not r.not_ready
    r.instead = {}
    prints(p, r"recorded NOT READY \(a seed is asked for\) at v=\d+")
    while (got := seed())[1] == 3:  # READY again meanwhile, as this standby is still there
        time.sleep(0.02)
    assert got[1] == 0
    got[0].close()
    prints(p, r"standby back in sync \(READY after v=\d+\)", p.text().count("(a seed is asked for)") + 1)

    def quiet():
        asked = len(p.w.asked)
        time.sleep(1)
        return all(l.startswith("SLOT") for l in p.w.lines()[asked:])

    fc.wait(quiet, "NOT READY once for each time that a seed is asked for")
    stop()
    return p


def case_replaced(work, auth):
    """They have another term: it leaves, and asks nothing more of anybody."""
    r = Record()
    p = primary(work, auth, r, shards=2)
    stop = keeps(p, p.linked(0), p.linked(1))
    assert once(p, OPEN)[0] == OK
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    stop()
    waiting = [p.ask(OPEN, shard=s) for s in (0, 1)]
    r.term = 1
    assert [pl.answered(s)[0] for s in waiting] == [FENCED] * 2
    prints(p, "this primary's term was replaced; withdrawn")
    assert once(p, OPEN)[0] == STANDBY and once(p, INDEX, 1, args=LOOKUP)[0] == STANDBY
    assert p.status()["role"] == "f"
    return p


def case_most(work, auth):
    """Who the primary is, most of the witnesses must say, and agree on the nodes."""
    r = Record()
    p = primary(work, auth, r, witnesses=3, learned=False)
    for w in p.witnesses:
        w.says = lambda line: None if line.startswith("SLOT") else r(line)
    r.space = p.uuid
    stop = keeps(p, p.linked())
    p.shows(live="1")

    def say(*slots):
        for w, s in zip(p.witnesses, slots):
            w.says = lambda line, s=s: s if line.startswith("SLOT") else r(line)

    def only(*slots):
        say(*slots)
        before = len(p.w.asked)
        fc.wait(lambda: len(p.w.asked) > before + 2, "it asks")
        return once(p, OPEN)[0]

    good, other = r.slot(), r.slot(ends="127.0.0.1:1 127.0.0.1:3")
    old = good.replace(f"SLOT {r.version}", "SLOT 1").replace(p.uuid, "-")
    for slots in [(good, None, None), (good, "NO no quorum", "SLOT 1 2"), (good, other, good),
                  (good, "NO ambiguous identity", good), (r.slot(slot=1),) * 3, (old, old, old),
                  (good.replace(f"{p.uuid} 0", f"{p.uuid} 1"),) * 3, (good.replace(p.uuid, "0" * 32),) * 3]:
        assert only(*slots) == STALE, slots
    say(old, None, good)
    fc.wait(lambda: once(p, OPEN)[0] == OK, "two of three name it")
    stop()
    return p


def case_older(work, auth):
    """A witness of an older build is passed over, and it says so once; so is one that does not answer."""
    r = Record()
    p = primary(work, auth, [lambda line: "NO unknown request" if not line.startswith("SLOT") else r.slot(), lambda _: None, r],
                learned=False)
    r.space = p.uuid
    stop = keeps(p, p.linked())
    prints(p, r"standby back in sync \(READY after v=\d+\)")
    said = f"witness 127.0.0.1:{p.w.at} does not know NOTREADY (an older binary): asking the next one; this group's " \
           "readiness is not protected until every witness is upgraded\n"
    assert p.text().count(said) == 1 and p.text().count("older binary") == 1, p.text()
    stop()
    return p


def case_told_once(work, auth):
    """Refused by the witnesses while its standby is away, it asks on and says so once, each time that it is away."""
    r = Record()
    p = primary(work, auth, r)
    n = p.linked()
    for times in (1, 2):
        stop = keeps(p, n)
        prints(p, r"standby back in sync \(READY after v=\d+\)", times)
        r.instead = {"NOTREADY": "NO quorum"}
        stop()
        n.s.close()
        asked = lambda: sum(l.startswith("NOTREADY") for l in p.w.lines())
        was = asked()
        fc.wait(lambda: asked() > was + 3, "it asks on")
        assert p.text().count("durable writes wait") == times, p.text()
        r.instead = {}
        prints(p, "NOT READY recorded; writes wait for the standby", times)
        n = p.fresh()
    return p


def case_flags(work, auth):
    """What cannot work with witnesses is refused, and makes nothing."""
    d = f"{work}/none"
    base = ["--shards", "1", "--port", "1", "--data-dir", d, *auth.args]
    w, pair = ["--witness", "127.0.0.1:9"], ["--replica-of", "127.0.0.1:9"]
    for args, why in [
            (w, "snc_server: --witness needs --replica-of, the group's other node, on a primary and on a standby: without "
                "it the node would acknowledge writes that no other node holds (TC-4)"),
            (w + pair + ["--async-replica"], "snc_server: --async-replica with --witness: the witnesses would promote a "
                                             "standby that lacks acknowledged writes (AFR-R-10)"),
            (w + pair + ["--host", "0.0.0.0"], "snc_server: --host 0.0.0.0 with --witness needs --admin-endpoint HOST:PORT, "
                                               "the address the witnesses dial this node's admin port at"),
            *((["--witness", x] + pair, "--witness takes [NAME@]HOST:PORT[,...]") for x in ("", "127.0.0.1", "127.0.0.1:x")),
    ]:
        e = subprocess.run([f"{BUILD}/snc_server", *base, *args], capture_output=True, text=True, timeout=20)
        assert e.returncode == 2 and why in e.stderr + e.stdout and not os.path.exists(d), (args, e)


def main():
    for name in sys.argv[2:] or [k[5:] for k in globals() if k.startswith("case_")]:
        case = globals()[f"case_{name}"]
        work = tempfile.mkdtemp(prefix="snc-talk-")
        auth = witness_state.Authority(BUILD, work)
        try:
            p = fc.in_time(case, work, auth)
            assert p is None or p.proc.poll() is None, p.text()
            print(f"{name}: {case.__doc__.splitlines()[0]}", flush=True)
        finally:
            for nodes in pl.nodes, sl.nodes:
                while nodes:
                    nodes.pop().kill()
            auth.stop()
            shutil.rmtree(work)


if __name__ == "__main__":
    main()
