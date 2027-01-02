#!/usr/bin/env python3
"""The requests by which a slot moves (tools/migrate.h), sent by hand beside snc_ctl, and what clients see of a move.

Two groups of two nodes each (tests/test_fail_closed.py): the slot starts at the first. The steps between are the
driver's, stopped with --stop-after.

Usage: test_moves.py BUILD_DIR [CASE ...]
"""
import os
import re
import socket
import struct
import sys
import tempfile
import threading
import time
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_fail_closed as fc  # noqa: E402

CONFLICT, REPLAYED_OLD, EXPIRED = 5, 13, 20
NAMES = {**fc.STATUS, CONFLICT: "E_VERSION_CONFLICT", EXPIRED: "E_SESSION_EXPIRED"}
SEQUENCED, REPLAYED = 4, 4
OBJECT = re.compile(r"[0-9a-f]{16}-[0-9a-f]{16}:\d+:256:\d+:\d+:(-|~|([0-9a-f]{2})+)")
REPORT = re.compile(r"\d \d+ [0-9a-f]+ \d+ \d+ \d+ [01] [01] \d+ \d+ \d+ \d+ flags=\d+ proof=[a-z-]+ "
                    r"arrived=[0-9a-f]+:\d+ authority=[0-9a-f]+")


def call(port, kind, op, target=b"\0" * 16, args=b"", flags=0, version=0):
    """(status, flags, version, ID, result) of one request, sent again while the primary waits for its lease."""
    end = time.time() + 5
    while True:
        with socket.create_connection(("127.0.0.1", port), 5) as s:
            s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, 1, target, version) + args)
            buf = b""
            while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf)[0]:
                got = s.recv(65536)
                assert got, "closed"
                buf += got
        _, _, fl, st = struct.unpack_from("<IBBH", buf)
        if st != fc.E_STALE or time.time() > end:
            return st, fl, struct.unpack_from("<Q", buf, 40)[0], buf[24:40], buf[48:]


def text(oid):
    return "{:016x}-{:016x}".format(*struct.unpack("<QQ", oid))


class Move:
    """A slot of node 1's with `n` accounts, and everything said about it."""

    def __init__(self, c, n=3):
        assert n > 1, "snc_load names the slot only then"
        self.c = c
        self.ids, self.slot = c.create(1, 1, in_slot=n - 1)
        self.authority = f"{int(c.lease_authority, 16):x}"  # the nodes write no leading zeros, snc_ctl does

    def until(self, step):
        out, err = self.c.ctl("move", "--stop-after", step, self.slot, 1)
        assert out == f"STOPPED {step}", out + err

    def done(self):
        out, err = self.c.ctl("move", self.slot, 1)
        assert out == "DONE", out + err

    def ask(self, k, what):
        r = self.c.ask(k, "MOVE " + what, 15)
        assert r, f"node {k} closed on MOVE {what[:60]}"
        return r

    def is_at(self):
        """The move under way: its ID as the requests have it, and its epoch."""
        f = re.search(r"move=(\S+)", self.c.placement()).group(1).split(":")
        return f"{int(f[0], 16):x}", f[4]

    def objects(self, k, last=0, have="0", move="0"):
        r = self.ask(k, f"EXPORT {self.slot} {move} {last} {have}").split()
        assert r[0] == "OBJS" and r[3] == f"authority={int(self.authority, 16):x}" and int(r[4]) == len(r) - 5, r
        assert all(OBJECT.fullmatch(o) for o in r[5:]), r
        return r


def good(r, word="OK"):
    assert r.startswith(word + " ") and REPORT.fullmatch(r[len(word) + 1:]), r
    return r.split()[1:]


def case_malformed(c):
    m = Move(c)
    s, auth = m.slot, f"authority={m.authority}"
    bad = ["NOPE", "NOPE x", "INFO", "INFO x", "INFO 4096", "HAVE", "SEAL", f"SEAL {s}", f"SEAL {s} 1 1 2",
           f"SEAL {s} zz 1 2 {auth}", f"SEAL {s} 1 1 2 authority=", f"SEAL {s} 1 1 2 authority={'1' * 17}",
           f"SEAL {s} 1 1 2 authority=AB", f"SEAL {s} 1 1 2 AUTHORITY=ab", f"SEAL {s} 1 1 2 ab",
           f"EXPORT {s}", f"EXPORT {s} 0", f"EXPORT {s} 0 0", f"EXPORT {s} 0 0 1", f"EXPORT {s} 0 0 {'1' * 20}",
           f"EXPORT {s} 0 0 -1", f"EXPORT {s} 0 0 1x", f"STAGE {s} 1 0 2 1 0 0 0", f"STAGE {s} 1 0 2 {auth} 1 0 0",
           f"STAGE {s} 1 0 2 {auth} 1 0 0 1"]
    o = text(fc.oid_bytes(m.ids[0]))
    for wrong in (f"{o}:1:256:1:1", f"{o}:1:256:1:1:-:-", f"{o[1:]}:1:256:1:1:-", f"{o.replace('-', '+')}:1:256:1:1:-",
                  f"{o}:1:256:1:1:abc", f"{o}:1:256:1:1:AB", "x"):
        bad.append(f"EXPORT {s} 0 0 1 {wrong}")
        bad.append(f"STAGE {s} 1 0 2 {auth} 0 0 0 1 {wrong}")
    for b in bad:
        assert m.ask(1, b) == "NO bad request", (b, m.ask(1, b))
    assert m.ask(1, f"NOPE {s}") == "NO unknown request"
    # Nothing is set aside for a count that the line does not hold.
    assert m.ask(1, f"EXPORT {s} 0 0 {'9' * 19}") == "NO bad request"


def case_requests(c):
    """Without a move under way."""
    m = Move(c)
    s, auth = m.slot, f"authority={m.authority}"
    assert m.ask(1, "ROLE") == f"ROLE p 1 {m.authority}" and m.ask(2, "ROLE") == "ROLE s 1 0"
    assert m.ask(1, "REFRESH") == "OK 1" and m.ask(1, "STATES") == "STATES 0"
    here = good(m.ask(1, f"INFO {s}"), "INFO")
    assert here[:4] == ["0", "0", "0", "0"] and here[6:11] == ["1", "1", "0", "1", "3"], here
    assert here[12:] == ["flags=0", "proof=ok", "arrived=0:0", auth], here
    there = good(m.ask(3, f"INFO {s}"), "INFO")
    assert there[6:12] == ["1", "0", "0", "1", "0", "0"] and there[13] == "proof=foreign", there
    good(m.ask(1, f"ACTIVATE {s}")), good(m.ask(3, f"ACTIVATE {s}"), "NO"), good(m.ask(2, f"ACTIVATE {s}"), "NO")
    assert good(m.ask(1, f"UNSEAL {s}")) == here
    have = m.ask(1, f"HAVE {s}").split()
    assert have[:2] == ["HAVE", "3"] and all(OBJECT.fullmatch(o) and o.endswith(":-") for o in have[2:]), have
    all_of = m.objects(1)
    assert all_of[1:3] == here[10:12] and not any(o.endswith(":-") for o in all_of[5:])
    bare = [o.rsplit(":", 1)[0] for o in all_of[5:]]
    assert sorted(bare) == sorted(o[:-2] for o in have[2:]) and {b[:33] for b in bare} == {
        text(fc.oid_bytes(i)) for i in m.ids}
    # Only what the other side does not have, or has older, comes with its bytes.
    got = m.objects(1, have=f"2 {bare[0]}:- {bare[1].split(':')[0]}:9:256:1:1:-")
    assert sorted(o.endswith(":-") for o in got[5:]) == [False, False, True], got
    for what in (f"SEAL {s} 1 1 2 {auth}", f"STAGE {s} 1 0 2 {auth} 0 0 0 0", f"STAGE {s} 1 0 2 {auth} 1 0 0 0"):
        assert m.ask(1, what) == "NO not the step of the move in progress", what
    for k, last, why in (1, 1, "E_MIGRATING"), (3, 0, "E_MOVED"), (2, 0, "E_LINEAGE"):
        assert m.ask(k, f"EXPORT {s} 1 {last} 0") == f"NO {why}", (k, why)


def case_steps(c):
    m = Move(c)
    s, auth = m.slot, f"authority={m.authority}"
    m.until("prepared")
    by, epoch = m.is_at()
    x = fc.oid_bytes(m.ids[0])
    images = m.objects(1)[5:]
    stage = f"STAGE {s} {by} 0 {epoch} {auth}"
    for no in 0, 1:
        good(m.ask(3, f"STAGE {s} {by} 0 {epoch} authority={no} 0 0 0 0")[3:], "E_LINEAGE")
        good(m.ask(1, f"SEAL {s} {by} 1 {epoch} authority={no}")[3:], "E_LINEAGE")
    good(m.ask(1, f"{stage} 0 0 0 0")[3:], "E_MOVED")
    assert m.ask(3, f"{stage} 1 0 0 0") == "NO not the step of the move in progress"
    f = images[0].split(":")
    other = text(fc.oid_bytes(fc.create_here(c.client[3])))
    # One bad object, and none is taken.
    for o, why in ((":".join([other, *f[1:]]), "E_BAD_ARGS"), (":".join([*f[:2], "1", *f[3:]]), "E_BAD_ARGS"),
                   (":".join([*f[:4], str(int(f[4]) ^ 1), f[5]]), "E_BAD_ARGS"),
                   (":".join([*f[:3], "9", *f[4:]]), "E_BAD_ARGS"), (":".join([*f[:5], f[5][2:]]), "E_BAD_ARGS"),
                   (":".join([*f[:5], "~"]), "E_BAD_ARGS"), (":".join([*f[:5], "-"]), "E_VERSION_CONFLICT"),
                   (f"0100000000000001-{'0' * 15}1:1:256:1:1:-", "E_LINEAGE"),
                   (f"{f[0][:-16]}{'0' * 16}:1:256:1:1:-", None)):
        r = m.ask(3, f"{stage} 0 0 0 {len(images)} {' '.join(images[1:])} {o}")
        assert r.startswith(f"NO {why or 'E_'}"), (o, r)
        assert m.ask(3, f"HAVE {s}") == "HAVE 0", o
    r = good(m.ask(3, f"{stage} 0 0 0 {len(images)} {' '.join(images)}"))
    assert r[0] == "0" and r[7] == "0" and r[10:12] == m.objects(1)[1:3], r
    assert fc.deposit(c.client[1], m.ids[0], 5) == fc.OK
    sealed = good(m.ask(1, f"SEAL {s} {by} 1 {epoch} {auth}"))
    assert sealed[:4] == ["2", "1", by, epoch] and sealed[4:6] == sealed[10:12] and sealed[6:8] == ["1", "0"], sealed
    assert sealed[13] == "proof=sealed", sealed
    assert re.search(rf"^snc: shard \d: slot {s} sealed for move {by} \({sealed[4]} objects\)$", open(f"{c.work}/n1.log").read(), re.M)
    assert good(m.ask(1, f"SEAL {s} {by} 1 {epoch} {auth}")) == sealed
    assert m.ask(1, "STATES") == f"STATES 1 {s}:2:0:{by}:{epoch}:1"
    st, _, _, _, body = call(c.client[1], 1, fc.OP_GET_BALANCE, x)
    assert (st, body) == (fc.E_MIGRATING, struct.pack("<QHHHH", 1, 1, 0, 0, 0)), (st, body)
    assert m.ask(1, f"UNSEAL {s}") == "NO its move is in progress"
    assert m.ask(1, f"EXPORT {s} {by}0 1 0") == "NO E_MIGRATING"
    m.until("staged")
    staged = good(m.ask(3, f"INFO {s}"), "INFO")
    assert staged[:7] == ["3", "0", by, epoch, *sealed[4:6], "1"] and staged[7] == "0", staged
    last = m.objects(1, last=1, move=by)
    assert last[1:3] == sealed[4:6]
    good(m.ask(3, f"ACTIVATE {s}"), "NO")
    m.until("committed")
    good(m.ask(3, f"ACTIVATE {s}"))
    now = good(m.ask(3, f"INFO {s}"), "INFO")
    assert now[0] == "1" and now[7] == "1" and now[12:15] == ["flags=0", "proof=ok", f"arrived={by}:{epoch}"], now
    assert m.ask(1, f"UNSEAL {s}") == "NO the slot is another group's"
    m.done()
    assert fc.balance(c.client[3], m.ids[0]) == (fc.OK, 1000005)
    st, _, _, _, body = call(c.client[1], 1, fc.OP_GET_BALANCE, x)
    assert (st, body) == (fc.E_MOVED, struct.pack("<QHHHH", int(epoch), 1, 0, 0, 0)), (st, body)


def case_aborted(c):
    """The slot is as it was, and the move that was given up is refused wherever it comes late."""
    m = Move(c)
    s, auth = m.slot, f"authority={m.authority}"
    m.until("staged")
    by, epoch = m.is_at()
    out, err = c.ctl("move", "--abort", s)
    assert out == "ABORTED", out + err
    r = good(m.ask(1, f"INFO {s}"), "INFO")
    assert (r[0], r[2], r[7], r[12]) == ("0", by, "1", "flags=1"), r
    assert fc.deposit(c.client[1], m.ids[0], 5) == fc.OK
    assert m.ask(1, f"SEAL {s} {by} 1 {epoch} {auth}") == "NO not the step of the move in progress"
    m.done()
    assert fc.balance(c.client[3], m.ids[0]) == (fc.OK, 1000005)
    out, err = c.ctl("move", s, 0)
    assert out == "DONE", out + err
    assert fc.balance(c.client[1], m.ids[0]) == (fc.OK, 1000005)


def case_deleted(c):
    """What was copied early and deleted before the seal is not there after the move."""
    m = Move(c)
    args = struct.pack("<qQBB6s64s96s", 0, 1, 1, 1, b"", b"e", b"n")
    st, _, _, gone, _ = call(c.client[1], 2, fc.ACCOUNT, fc.oid_bytes(m.ids[0]), args)
    assert st == fc.OK
    m.until("copied")
    assert m.ask(3, f"INFO {m.slot}").split()[11] == "4"
    assert call(c.client[1], 3, 0, gone)[0] == fc.OK
    m.done()
    assert call(c.client[3], 1, fc.OP_GET_BALANCE, gone)[0] == fc.E_NOT_FOUND
    assert m.ask(3, f"HAVE {m.slot}").split()[1] == "3"
    assert all(fc.balance(c.client[3], i) == (fc.OK, 1000000) for i in m.ids)


def case_sessions(c):
    """A numbered deposit whose answer is lost, then a move: docs/RETRIES.md."""
    m = Move(c, 2)
    x = fc.oid_bytes(m.ids[0])
    old, new = (c.client[k] + m.slot % 2 for k in (1, 3))  # the shard that has the slot, at either group
    session, other = (call(p, 7, 0)[3] for p in (old, new))

    def send(port, of, n):
        args = of + struct.pack("<QqQ", n, 100, 1)
        st, fl, _, _, _ = call(port, 1, fc.OP_DEPOSIT, x, args, SEQUENCED)
        return NAMES[st], bool(fl & REPLAYED)

    def deposit(port, of, n):
        return *send(port, of, n), (fc.balance(c.client[3 if moved else 1], m.ids[0])[1] - 1000000) // 100
    moved = False
    assert deposit(old, session, 1) == ("OK", False, 1)
    m.until("staged")
    assert [send(old, session, n) for n in (1, 2)] == [("OK", True), ("E_MIGRATING", False)]  # AFR-G-60
    m.done()
    moved = True
    for port, of, n, want in ((old, session, 1, ("OK", True, 1)), (old, session, 2, ("E_MOVED", False, 1)),
                              (new, session, 1, ("E_SESSION_EXPIRED", False, 1)), (new, other, 1, ("OK", False, 2))):
        assert deposit(port, of, n) == want, (want, n)
    out, err = c.ctl("move", m.slot, 0)
    assert out == "DONE", out + err
    moved = False
    assert deposit(old, session, 1) == ("OK", True, 2)


def case_race(c):
    """Two clients change one version, and both send it again wherever the slot goes."""
    m = Move(c, 2)
    x = fc.oid_bytes(m.ids[0])
    won = [0, 0]
    at, lock = [1], threading.Lock()

    def client(i):
        for _ in range(60):
            while True:
                st, _, version, _, _ = call(c.client[at[0]], 1, fc.OP_GET_BALANCE, x)
                if st == fc.OK:
                    break
                with lock:
                    at[0] = 4 - at[0]
            while True:
                st = call(c.client[at[0]], 1, fc.OP_DEPOSIT, x, struct.pack("<qQ", 1, 1), 0, version)[0]
                if st not in (fc.E_MOVED, fc.E_MIGRATING):
                    break
                with lock:
                    at[0] = 4 - at[0]
            assert st in (fc.OK, CONFLICT), st
            won[i] += st == fc.OK
    both = [threading.Thread(target=client, args=(i,)) for i in (0, 1)]
    [t.start() for t in both]
    to = 1
    while any(t.is_alive() for t in both):
        out, err = c.ctl("move", m.slot, to)
        assert out == "DONE", out + err
        to = 1 - to
    [t.join() for t in both]
    here = c.client[1 if to == 1 else 3]
    st, _, version, _, _ = call(here, 1, fc.OP_GET_BALANCE, x)
    got = fc.balance(here, m.ids[0])[1] - 1000000
    print(f"  {got} of 120 changes, won by {won}, {m.ask(1, 'REFRESH').split()[1]} epochs")
    assert got == sum(won) == version - 1 and min(won) > 0, (got, won, version)


def case_long(c):
    """A slot comes in one line: past what any other request may have, up to 256 MiB, and within the same half second."""
    m = Move(c)
    filler = (" " * (1 << 20)).encode()

    def send(mib):
        with socket.create_connection(("127.0.0.1", c.admin[1]), 10) as s:
            try:
                s.sendall(b"MOVE INFO ")
                for _ in range(mib):
                    s.sendall(filler)
                s.sendall(f"{m.slot}\n".encode())
                return s.recv(4)
            except OSError:
                return b""

    # 255 MiB take most of the half second, and more than all of it over TLS on a slow machine.
    most = 64 if os.environ.get("SNC_TEST_TLS") else 255
    for mib in 1, 16, most:
        assert any(send(mib) == b"INFO" for _ in range(5)), mib
    assert send(257) == b""
    assert m.ask(1, "REFRESH") == "OK 1"


def case_asks(c):
    """How the nodes and the witnesses ask for a move: in TLS mode on connections that stay, unless SNC_HA_KEEP=0; and
    what SNC_TRACE says of the move."""
    tls = bool(os.environ.get("SNC_TEST_TLS"))
    for keep in "1", "0":
        with tempfile.TemporaryDirectory(prefix="snc-moves-") as work, \
                mock.patch.dict(os.environ, SNC_TRACE="1", SNC_HA_KEEP=keep):
            d = fc.Cluster(work)
            try:
                m = Move(d)
                m.done()
            finally:
                d.stop()
            said = {n: open(os.path.join(work, n), errors="replace").read() for n in os.listdir(work)
                    if os.path.isfile(os.path.join(work, n))}
        asks = [(n[0], *a) for n, text in said.items()
                for a in re.findall(r"ha_ask caller=(\S+) verb=(.*) port=\d+ conn=(\S+) ok=1", text)]
        kept = {(who, verb) for who, _, verb, how in asks if how == "kept"}
        assert kept == ({("n", "PLACEMENT SYNC"), ("w", "READ placement"), ("w", "PREPARE placement")}
                        if tls and keep == "1" else set()), (keep, kept)
        assert any(how == "handshake" for *_, how in asks) == bool(kept)
        all_said = "".join(said.values())
        for line in (r"move_stage_req slot=\d+ final=1 objs=\d+ decode_ms=\S+ control_check_ms=\S+ current=1",
                     r"seal slot=\d+ move=[0-9a-f]+ on_shard_ms=\S+ wait_lsn_ms=\S+ status=OK",
                     r"export slot=\d+ move=[0-9a-f]+ final=1 have=\d+ out=\d+ on_shard_ms=\S+ status=OK",
                     r"stage_begin slot=\d+ move=[0-9a-f]+ final=1 objs=\d+ shard=\d+",
                     r"stage_unit slot=\d+ move=[0-9a-f]+ final=1 phase=stage unit_us=\d+ put=\d+ dropped=0 "
                     r"pending=\d+ status=OK",
                     r"stage_end slot=\d+ move=[0-9a-f]+ final=1 objs=\d+ units=\d+ .*status=OK",
                     r"slot_active slot=\d+ move=[0-9a-f]+ epoch=2"):
            assert re.search(r"^T \d+ \d+ " + line, all_said, re.M), line


if __name__ == "__main__":
    cases = {n[5:]: f for n, f in globals().items() if n.startswith("case_")}
    for name in sys.argv[2:] or cases:
        with tempfile.TemporaryDirectory(prefix="snc-moves-") as work:
            c = fc.Cluster(work)
            try:
                cases[name](c)
            except BaseException:
                print(f"  {name}: FAILED", flush=True)
                raise
            finally:
                c.stop()
        print(f"  {name}: right", flush=True)
    print("test_moves: OK")
