#!/usr/bin/env python3
"""What one real server does with transfers to and from other groups. It is test_node_link.py's: group 2, with one shard;
groups 0 and 1 are played here.

  missing  a credit for an account that is not there goes back as a refund
  odd      a follow-up that is none, or not whole, is not run, and the server goes on
  foreign  one for a slot of a third group is dropped and not passed on
  ahead    one of a newer map waits for that map, which the server then asks for at once
  full     while SNC_LINK_HOLD_MAX of them wait here, nothing more is read
  lost     what a link lost, or could not take, is sent again once it is up
  late     the answer to a payment whose sender cannot be reached is not kept: the sender is told that it ended
  retired  what a run of a member sent under a map to come goes when that run does
  budget   1024 open transfers at another group hold up new ones, unless that group is out of reach
  sums     every counter of the links after one transfer each way, and after endings of more than is open
  epoch32  links carry the low half of the epoch, so epochs end below 2^32 (docs/MIGRATION.md). What a server does past
           that: adopted one by one, transfers between groups stop
  skipped, restarted  2^32 - 1 passed it by, or it starts at 2^32: then what has the new epoch is taken

Usage: test_link_transfers.py BUILD [CASE...]
"""
import os
import re
import socket
import struct
import sys
import tempfile
import time

import test_fail_closed as fc
import test_node_link as nl
from test_node_link import (BOUNCED, COUNTED_BY_RECEIVER, COUNTED_BY_SENDER, CREDIT, END, FORGET, SETTLE, SETTLED, START,
                            made_by, pay, slot)

DEPOSIT = 1003
OVERLOADED = 9
ENV = {"full": {"SNC_LINK_HOLD_MAX": "8"}}


class Peer(nl.Peer):
    """Also keeps control frames, and can be out of reach."""

    def __init__(self, *a):
        self.deaf, self.taken, self.ended, self.beats = False, [], 0, 0
        super().__init__(*a)

    def read(self, s):
        if self.deaf:
            return s.close()
        self.taken.append(s)
        me = self

        class Seen:
            def recv(self, n):
                b = s.recv(n)
                if n == 64 and len(b) == 64:
                    f = struct.unpack(nl.FRAME, b)
                    me.ended += struct.unpack("<Q", f[0][:8])[0] if f[5] == END else 0
                    me.beats = f[2] if f[5] == nl.HEARTBEAT else me.beats
                return b

            def sendall(self, b):
                s.sendall(b)
        super().read(Seen())

    def cut(self, deaf):
        self.deaf = deaf
        for s in self.taken:
            s.shutdown(socket.SHUT_RDWR)
        self.taken = []


class Cluster(nl.Cluster):
    def audit(self):
        """(unsettled, held, misrouted)"""
        w = fc.ask(self.admin, "AUDIT").split()
        return int(w[3]), int(w[5]), int(w[6])

    def until(self, name, n, timeout=10):
        fc.wait(lambda: self.gauge(name) == n, f"{name}={n}, not {self.gauge(name)}", timeout)

    def has(self, x, cents):
        fc.wait(lambda: fc.balance(self.port, x) == (fc.OK, START + cents), f"{cents}, not {fc.balance(self.port, x)}")


def hexed(o):
    return "%016x%016x" % struct.unpack("<QQ", o)


def quiet(c, peer, x):
    """All that was sent before has been dealt with: a payment behind it is answered."""
    other = nl.oid(7777)
    other = next(o for o in map(nl.oid, range(200, 400)) if c.map()[2][slot(o)] == peer.group)
    seq = quiet.seq = quiet.seq + 1
    pay(peer, c.epoch(), other, x, seq, 1)
    fc.wait(lambda: any(struct.unpack_from("<Q", f[8])[0] == seq for f in peer.saw(SETTLE, x, other)), "an answer")


quiet.seq = 0


def case_missing(c):
    peer, s = c.peers[0], made_by(c, 0)
    gone = made_by(c, 2)
    pay(peer, 1, s, gone, 9, 100)
    fc.wait(lambda: peer.saw(BOUNCED, gone, s), "the refund")
    f, = peer.saw(BOUNCED, gone, s)
    assert f[3:5] == (0, 16) and f[6] == COUNTED_BY_RECEIVER and f[8] == struct.pack("<QQ", 9, 100), f
    # Likewise one for an op nobody knows.
    x = fc.oid_bytes(fc.create_here(c.port))
    peer.send(1, s, x, 4242, 5, fail_op=FORGET)
    fc.wait(lambda: peer.saw(FORGET, x, s), "the answer of its choice")
    f, = peer.saw(FORGET, x, s)
    assert f[4] == 8 and f[8][:8] == struct.pack("<Q", 5), f


def case_odd(c):
    peer, s, x = c.peers[0], made_by(c, 0), fc.create_here(c.port)
    b = fc.oid_bytes(x)
    peer.send(1, s, b, DEPOSIT, 100, 1, fail_op=BOUNCED)
    peer.send(1, s, b, DEPOSIT, 100, 1)
    peer.send(1, s, b, CREDIT, 1, fail_op=BOUNCED)
    peer.send(1, bytes(16), b, CREDIT, 1, 100, fail_op=BOUNCED)
    peer.send(1, s, b, FORGET, 1, 2)
    quiet(c, peer, b)
    c.has(x, 1)
    fc.wait(lambda: peer.ended == 5, "the word that none is open")
    assert c.text().count(f"dropped a follow-up to op {DEPOSIT}, which is not a follow-up op") == 1, c.text()
    assert {f[2] for f in peer.got} == {SETTLE}, peer.got


def case_foreign(c):
    peer, s, far = c.peers[0], made_by(c, 0), made_by(c, 1)
    pay(peer, 1, s, far, 1, 100)
    fc.wait(lambda: peer.ended == 1, "the word that it ended")
    assert c.audit() == (0, 0, 1)
    assert not c.peers[1].got


def case_ahead(c):
    peer, s, x = c.peers[0], made_by(c, 0), fc.create_here(c.port)
    moving = made_by(c, 1)
    pay(peer, 2, s, fc.oid_bytes(x), 1, 100)
    pay(peer, 1, made_by(c, 0, but=s), fc.oid_bytes(x), 1, 1)
    c.has(x, 1)
    assert c.audit()[1] == 1 and c.gauge("intake_link_held_now") == 1 and c.gauge("emits_now") == 0
    assert " emits_held=1 " in fc.ask(c.admin, "RESOURCES")
    c.write(2, slot(moving), 0)
    at = time.time()
    c.has(x, 101)
    assert time.time() - at < 0.7, "it waited for the next poll"
    c.until("intake_link_held_now", 0)


def case_full(c):
    peer, s, x = c.peers[0], made_by(c, 0), fc.create_here(c.port)
    for n in range(20):
        pay(peer, 2, s, fc.oid_bytes(x), n + 1, 1)
    c.until("intake_link_held_now", 8)
    c.until("intake_link_paused", 1)
    assert c.gauge("intake_link_pauses") == 1
    fc.wait(lambda: peer.beats & 1, "a heartbeat that says so")
    time.sleep(1.5)  # longer than silence may last
    assert c.gauge("intake_link_held_now") == c.gauge("intake_link_held_peak") == 8 and c.gauge("xnode_silence_closes") == 0
    c.write(2, slot(made_by(c, 1)), 0)
    c.has(x, 20)
    c.until("intake_link_paused", 0)
    assert c.gauge("intake_link_held_peak") == 8


def case_lost(c):
    peer, far, x = c.peers[0], made_by(c, 0), fc.create_here(c.port)
    b = fc.oid_bytes(x)
    assert fc.transfer(c.port, x, hexed(far), 7) == fc.OK
    fc.wait(lambda: peer.saw(CREDIT, b, far), "the credit")
    passes = c.gauge("intake_resume_passes")
    peer.cut(deaf=True)
    c.until("xnode_links_bound", 1)
    assert fc.transfer(c.port, x, hexed(far), 5) == fc.OK
    c.until("xnode_unbound_purged", 1)
    assert c.audit()[0] == 2 and c.gauge("emits_now") == 0
    peer.got.clear()
    peer.cut(deaf=False)
    c.bound()
    fc.wait(lambda: len({f[8] for f in peer.saw(CREDIT, b, far)}) == 2, "both again")
    assert c.gauge("intake_resume_passes") > passes
    for f in {f[8] for f in peer.saw(CREDIT, b, far)}:
        peer.send(1, far, b, SETTLE, struct.unpack_from("<Q", f)[0], SETTLED, flags=COUNTED_BY_RECEIVER)
    fc.wait(lambda: c.audit()[0] == 0, "both settle")
    assert fc.balance(c.port, x) == (fc.OK, START - 12)
    fc.wait(lambda: len(peer.saw(FORGET, b, far)) >= 2, "both are forgotten")
    assert {f[4] for f in peer.saw(FORGET, b, far)} == {8}


def case_late(c):
    peer, s, x = c.peers[0], made_by(c, 0), fc.create_here(c.port)
    b = fc.oid_bytes(x)
    peer.cut(deaf=True)
    c.until("xnode_links_bound", 1)
    pay(peer, 1, s, b, 1, 100)
    c.has(x, 100)
    c.until("xnode_end_owed", 1)
    assert c.gauge("xnode_held_for_peers") == 0 and not peer.saw(SETTLE, b, s)
    peer.held = 0
    peer.cut(deaf=False)
    c.bound()
    c.until("xnode_end_owed", 0)
    fc.wait(lambda: peer.saw(nl.QUERY, b, s), "the account asks whether it may forget the payment")
    f = peer.saw(nl.QUERY, b, s)[0]
    assert f[3:5] == (FORGET, 8) and f[6] == COUNTED_BY_SENDER, f


def case_retired(c):
    peer, s, x = c.peers[0], made_by(c, 0), fc.create_here(c.port)
    for n in range(3):
        pay(peer, 2, s, fc.oid_bytes(x), n + 1, 1)
    c.until("intake_link_held_now", 3)
    with peer.lock:
        peer.inc, peer.held = 2, 0
        peer.out.close()
        peer.out = None
    peer.cut(deaf=False)
    c.until("xnode_retirements", 1)
    c.until("xnode_retire_purged", 3)
    assert c.gauge("intake_link_held_now") == 0 and c.gauge("xnode_held_for_peers") == 0
    c.write(2, slot(made_by(c, 1)), 0)
    c.adopt(2)
    c.bound()
    quiet(c, peer, fc.oid_bytes(x))
    c.has(x, 1)


def case_budget(c):
    peer, far = c.peers[0], hexed(made_by(c, 0))
    sources = [fc.create_here(c.port) for _ in range(70)]
    got = [fc.transfer(c.port, x, far, 1) for x in sources for _ in range(15)]
    assert got == [fc.OK] * 1024 + [OVERLOADED] * (len(got) - 1024), (got.count(fc.OK), set(got))
    assert c.gauge("intake_exchanges_live") == c.gauge("xnode_remote_live") == 1024
    assert c.gauge("intake_refused_exchange") == len(got) - 1024
    fc.wait(lambda: peer.held == 1024, "all of them")
    # The first word of an end on a connection has everything sent again; the next only makes room.
    for n in 1024, 24:
        with peer.lock:
            peer.held -= n
            peer.raw(END, struct.pack("<QQ", n, 0), struct.pack("<QQ", 0, peer.peer))
        fc.wait(lambda: n == 24 or peer.rx == 2048, "all of them again")
    c.until("xnode_remote_live", 1000)
    assert fc.transfer(c.port, sources[-1], far, 1) == fc.OK
    # Out of reach for 3 s, it no longer counts.
    peer.stop = True
    peer.out.close()
    peer.cut(deaf=True)
    c.until("xnode_entries_quarantined", 1)
    assert c.gauge("xnode_debt") == 1001 and c.gauge("intake_exchanges_live") <= 1
    assert fc.transfer(c.port, sources[-1], far, 1) == fc.OK


def case_sums(c):
    peer, s, far, x = c.peers[0], made_by(c, 0), made_by(c, 0), fc.create_here(c.port)
    b = fc.oid_bytes(x)
    pay(peer, 1, s, b, 1, 100)
    fc.wait(lambda: peer.saw(SETTLE, b, s), "the answer")
    peer.send(1, s, b, FORGET, 1)
    assert fc.transfer(c.port, x, hexed(far), 7) == fc.OK
    fc.wait(lambda: peer.saw(CREDIT, b, far), "the credit")
    peer.send(1, far, b, SETTLE, 1, SETTLED, flags=COUNTED_BY_RECEIVER)
    fc.wait(lambda: peer.saw(FORGET, b, far), "it is forgotten")
    quiet(c, peer, b)
    time.sleep(0.2)
    now = lambda: {k: int(v) for k, v in re.findall(r" s0\.xnode_(\w+)=(\d+)", fc.ask(c.admin, "GAUGES")) if v != "0"}  # noqa: E731
    want = {"accounting": 1, "hb_ms": 100, "dead_ms": 1000, "release_ms": 3000, "block_ms": 2000, "incarnation": 1,
            "highest_incarnation": 1, "remote_live": 1, "links_bound": 2, "entries": 2, "entry_slots": 2, "bindings": 2,
            "identified": 2, "syncs_sent": 2, "syncs_exact": 2, "ends_sent": 1, "end_items_sent": 1, "replies_pushed": 2,
            "replies_returned": 1, "dispositions": 1}
    first = now()
    beats = first.pop("heartbeats_sent")
    assert first == want, (first, want)
    time.sleep(1)
    assert 8 <= now()["heartbeats_sent"] - beats <= 24, (beats, now())  # two links, each every 100 ms
    with peer.lock:
        peer.raw(END, struct.pack("<QQ", 5, 0), struct.pack("<QQ", 0, peer.peer))
        for _ in range(4):
            peer.send(1, far, b, SETTLE, 1, SETTLED, flags=COUNTED_BY_RECEIVER)
    c.until("xnode_end_underflow", 5)
    line = "snc: node link: link 0 member 0: count ({}) underflow (have {}, ending {})\n"
    assert line.format("END", 1, 5) in c.text() and line.format("counted reply", 0, 1) in c.text(), c.text()
    assert now()["end_underflow"] == c.text().count(" underflow (have ")


def case_epoch32(c):
    peer, s, far, x = c.peers[0], made_by(c, 0), made_by(c, 0), fc.create_here(c.port)
    b, moving = fc.oid_bytes(x), made_by(c, 1)
    pay(peer, 1, s, b, 1, 100)
    c.has(x, 100)
    fc.wait(lambda: peer.saw(SETTLE, b, s), "the answer")
    peer.send(1, s, b, FORGET, 1)
    top = 2**32 - 1
    c.write(top, slot(moving), 0)
    c.adopt(top)
    c.write(top + 1, slot(moving), 1)
    c.adopt(top + 1)
    pay(peer, 1, s, b, 1, 100)
    pay(peer, top, s, b, 1, 100)
    pay(peer, 0, s, b, 2, 100)
    peer.got.clear()
    assert fc.transfer(c.port, x, hexed(far), 7) == fc.OK
    time.sleep(1)
    assert fc.balance(c.port, x) == (fc.OK, START + 93) and not peer.got, peer.got
    assert c.audit()[:1] in ((1,), (2,)), c.audit()


def past32(c, get_there):
    peer, s, x, moving = c.peers[0], made_by(c, 0), fc.create_here(c.port), made_by(c, 1)
    b = fc.oid_bytes(x)
    before = 2**32 - 2
    c.write(before, slot(moving), 0)
    c.adopt(before)
    pay(peer, before, s, b, 1, 100)
    c.has(x, 100)
    fc.wait(lambda: peer.saw(SETTLE, b, s), "the answer")
    peer.send(before, s, b, FORGET, 1)
    get_there(moving)
    pay(peer, before, s, b, 1, 100)
    pay(peer, 0, s, b, 2, 10)
    c.has(x, 110)
    time.sleep(1)
    c.has(x, 110)


def case_skipped(c):
    past32(c, lambda moving: c.jump((2**32 - 1, slot(moving), 1), (2**32, slot(moving), 0)))


def case_restarted(c):
    def again(moving):
        for n in (2**32 - 1, 2**32):
            c.write(n, slot(moving), n % 2)
            c.adopt(n)
        c.server.kill()
        c.server.wait()
        c.start()
    past32(c, again)


if __name__ == "__main__":
    nl.Peer = Peer
    cases = {n[5:]: f for n, f in globals().items() if n.startswith("case_")}
    for name in sys.argv[2:] or cases:
        with tempfile.TemporaryDirectory(prefix="snc-ltr-") as work:
            c = None
            os.environ.update(ENV.get(name, {}))
            try:
                c = Cluster(work, 2)
                cases[name](c)
                for g in (*["end_underflow"] * (name != "sums"), "held_underflow", "debt_increases", "uncounted", "drops_to_resume", "handoff_drops"):
                    assert c.gauge(f"xnode_{g}") == 0, g
            except BaseException:
                print(open(f"{work}/log").read()[-3000:] if os.path.exists(f"{work}/log") else "", flush=True)
                raise
            finally:
                if c:
                    c.stop()
                for k in ENV.get(name, {}):
                    del os.environ[k]
        print(f"  {name}: right", flush=True)
    print("test_link_transfers: OK")
