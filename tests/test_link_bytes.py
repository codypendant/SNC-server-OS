#!/usr/bin/env python3
"""The links between groups, byte by byte (docs/CROSS_NODE_EXCHANGE_DESIGN.md 2): one real server of group 0, and group 1
with one shard and two members played here.

  hello    what the server says first, and what it answers; whom it refuses, and what it says of that
  bound    nothing is counted there before both sides named the same run, nor while the other is blocked
  counts   the word on how many are open: taken from the run and for the connection there is, from no other
  runs     an older run is refused, a newer one while the older talks; then it takes its place, connections and all
  moved    a link that the wrong member took goes to the one that talks; another connection of a member ends its first
  silent   who says nothing, or does not see this side's connection, is dropped
  let_go   a member that is gone, blocked or not bound no longer holds up new work, and its count is kept until it is back
  port     nothing is dialed before the port is open
  waits    so does one whose standby is there and acknowledges nothing, for as long as that is so
  alone    a primary without its standby tells the others, leaves, and comes back as a new run
  promoted a standby has no links; once it is the primary it opens them
  fenced   a primary that another replaced closes them
  number   without a number for its run no link opens
  off      SNC_XNODE_ACCOUNTING=off: links come up at once, and only to others like it

Usage: test_link_bytes.py BUILD [CASE...]
"""
import contextlib
import os
import re
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

import test_fail_closed as fc
ONLY = sys.argv[2:]
import test_retry_refund as rr  # noqa: E402: it takes the cases away
import witness_state
from ports import free_ports

BUILD = sys.argv[1]
HELLO = "<4sHHIIQQQHBBI"
ANSWER = "<4sIQQH6s"
FRAME = "<QQQQIIBBBBI16s"
DATA, END, SYNC, HEARTBEAT = range(4)
PAUSED, BLOCKED = 1, 2


class Wire:
    """One connection: what comes is kept, and the time at which it ended."""

    def __init__(self, s, head):
        self.s, self.frames, self.ended, self.beats = s, [], None, None
        self.head = b""
        s.settimeout(10)
        while len(self.head) < head:
            d = s.recv(head - len(self.head))
            if not d:
                break
            self.head += d
        s.settimeout(None)
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        b = b""
        with contextlib.suppress(OSError):
            while d := self.s.recv(65536):
                b += d
                while len(b) >= 64:
                    self.frames.append((time.time(), struct.unpack(FRAME, b[:64])))
                    b = b[64:]
        self.ended = time.time()

    def all(self, kind):
        return [f for _, f in list(self.frames) if f[7] == kind]

    def raw(self, kind, a=0, b=0, c=0, d=0, op=0):
        self.s.sendall(struct.pack(FRAME, a, b, c, d, op, 0, 0, kind, 0, 0, 0, bytes(16)))

    def sync(self, conn, seq, received, held, run):
        self.raw(SYNC, conn, received, held, run, seq)

    def end(self, n, run):
        self.raw(END, n, d=run)

    def beat(self, conn, received=0, op=0):
        """Says that from now on, every 50 ms."""
        first, self.beats = self.beats is None, (conn, received, op)
        self.raw(HEARTBEAT, conn, received, op=op)
        if first:
            threading.Thread(target=self.beating, daemon=True).start()

    def beating(self):
        with contextlib.suppress(OSError):
            while self.ended is None:
                time.sleep(0.05)
                conn, received, op = self.beats
                if conn is not None:
                    self.raw(HEARTBEAT, conn, received, op=op)

    def quiet(self):
        """Stays open and says nothing."""
        self.beats = (None, 0, 0)

    def gone(self, what, timeout=5):
        fc.wait(lambda: self.ended, what, timeout)

    def close(self):
        with contextlib.suppress(OSError):
            self.s.shutdown(socket.SHUT_RDWR)
        self.s.close()


class Server:
    def __init__(self, work, *more, env=None, auth=None):
        self.work, self.more, self.env = work, more, env or {}
        self.port, self.admin, self.link, *self.at = free_ports(5, span=2)
        self.peers = [socket.create_server(("127.0.0.1", p)) for p in self.at]
        self.mine = None if auth else witness_state.Authority(BUILD, work)
        self.auth, self.wires = auth or self.mine, []
        self.p, self.standby, self.waiting = None, None, []

    def start(self):
        members = "|".join(f"127.0.0.1:{p}:1" for p in self.at)
        args = ["--port", str(self.port), "--admin-port", str(self.admin), "--cluster",
                f"127.0.0.1:{self.link}:2,{members}", "--group", "0", "--member", "0", "--links-generation-file",
                f"{self.work}/gen", *self.auth.args, *self.more]
        self.p = subprocess.Popen([f"{BUILD}/snc_server", *args], stdout=open(f"{self.work}/log", "a"),
                                  stderr=subprocess.STDOUT, env={**os.environ, **self.env})
        fc.wait(lambda: fc.ask(self.admin, "HEALTH"), "the server")

    def keep_standby(self, at):
        uuid = re.search(r"space uuid (\w+)", self.text())[1]
        self.standby = subprocess.Popen(
            [f"{BUILD}/snc_server", "--shards", "2", "--port", str(free_ports(1, span=2)[0]), "--standby", str(at), "--data-dir",
             f"{self.work}/s", "--space-uuid", uuid, *self.auth.args], stdout=open(f"{self.work}/standby", "a"),
            stderr=subprocess.STDOUT)
        self.until("xnode_blocked", 0, 10)

    def text(self):
        return open(f"{self.work}/log").read()

    def says(self, line, timeout=5):
        fc.wait(lambda: line in self.text(), f"the line {line!r}", timeout)

    def gauge(self, name, shard=0):
        return int(re.search(rf" s{shard}\.{name}=(\d+)", fc.ask(self.admin, "GAUGES"))[1])

    def until(self, name, n, timeout=5):
        fc.wait(lambda: self.gauge(name) == n, f"{name}={n}, not {self.gauge(name)}", timeout)

    def sums(self, **want):
        for name, n in want.items():
            self.until(f"xnode_{name}", n)

    def accepts(self, member=0, shard=0, timeout=10):
        """The next connection of that shard to that member."""
        self.peers[member].settimeout(timeout)
        while not (mine := [w for w in self.waiting if w.to == (member, shard)]):
            w = Wire(self.peers[member].accept()[0], 48)
            w.to = member, struct.unpack(HELLO, w.head)[2]
            self.wires.append(w)
            self.waiting.append(w)
        self.waiting.remove(mine[0])
        return mine[0]

    def dial(self, run=5, member=0, conn=None, seq=1, shard=0, magic=b"SCN2", group=1, its=0, crc=None, version=2, flags=1):
        conn = conn or run * 100 + seq
        s = socket.create_connection(("127.0.0.1", self.link + shard), 5)
        crc = self.crc if crc is None else crc
        s.sendall(struct.pack(HELLO, magic, group, its, crc, version, 1, conn, run, member, flags, 0, seq))
        w = Wire(s, 32)
        w.conn, w.seq = conn, seq
        self.wires.append(w)
        return w

    def meet(self, member=0, run=5):
        """Both connections to shard 0 there are, and that run is named on the one the server made."""
        out = self.accepts(member)
        h = struct.unpack(HELLO, out.head)
        self.crc, self.run, out.conn, out.seq = h[3], h[7], h[6], h[11]
        out.s.sendall(struct.pack(ANSWER, b"SNCA", 0, out.conn, run, member, bytes(6)))
        back = self.dial(run, member)
        assert len(back.head) == 32, self.text()
        back.beat(out.conn)
        return out, back

    def bind(self, member=0, run=5, held=0):
        out, back = self.meet(member, run)
        back.sync(out.conn, out.seq, 0, held, self.run)
        self.until("xnode_links_bound", 1)
        return out, back

    def stop(self):
        for w in self.wires:
            w.close()
        for s in self.peers:
            s.close()
        for p in filter(None, (self.p, self.standby)):
            p.kill()
            p.wait()
        if self.mine:
            self.mine.stop()


def case_hello(c):
    w, far = c.accepts(), c.accepts(shard=1)
    h = struct.unpack(HELLO, w.head)
    assert h[:3] == (b"SCN2", 0, 0) and h[4:6] == (2, 1) and h[6] != 0 and h[7:] == (h[7], 0, 1, 0, h[11]), h
    other = struct.unpack(HELLO, far.head)
    assert other[2] == 1 and {h[7], other[7]} == {1, 2} and other[3] == h[3], (h, other)
    c.crc = h[3]
    a = c.dial(shard=1, conn=77)
    assert a.head == struct.pack(ANSWER, b"SNCA", 0, 77, other[7], 0, bytes(6)), a.head
    # However the bytes are cut, they are one Hello and two frames.
    unknown = struct.pack(FRAME, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, bytes(16))
    sent = struct.pack(HELLO, b"SCN2", 1, 0, c.crc, 2, 1, 9, 5, 0, 1, 0, 1) + 2 * unknown
    for i, cut in enumerate((len(sent), 3, 47, 49, 130)):
        with socket.create_connection(("127.0.0.1", c.link), 5) as s:
            s.sendall(sent[:cut])
            time.sleep(0.05)
            s.sendall(sent[cut:])
            c.until("xnode_ignored_frames", 2 * i + 2)
    ours = f"(its cluster shape crc {c.crc:08x}, ours {c.crc:08x})"
    for why, more in {
            "group 1 shard 0: not a node link " + ours: {"magic": b"SNC2"},
            "group 1 shard 0: another wire version " + ours: {"version": 3},
            f"group 1 shard 0: another cluster (its cluster shape crc 00000007, ours {c.crc:08x})": {"crc": 7},
            "group 0 shard 0: no such peer " + ours: {"group": 0},
            "group 2 shard 0: no such peer " + ours: {"group": 2},
            "group 1 shard 1: no such peer " + ours: {"its": 1},
            "group 1 shard 0: no such member " + ours: {"member": 2},
            "group 1 shard 0 member 0: cross-node accounting off there, on here (SNC_XNODE_ACCOUNTING must match on "
            "every node)": {"flags": 0}}.items():
        assert c.dial(**more).head == b"", why
        c.says(f"snc: node link: refused {why}\n")
    with socket.create_connection(("127.0.0.1", c.link), 5) as s:
        s.sendall(b"SNCL" + bytes(20))
        assert s.recv(1) == b""
    c.says("snc: node link: refused a peer: wire v1, this node speaks v2 (upgrade every node)\n")
    c.until("link_version_refusals", 2)
    c.until("link_accounting_refusals", 1)


def case_bound(c):
    out, back = c.meet()
    time.sleep(0.5)
    assert (c.gauge("xnode_links_bound"), c.gauge("xnode_bindings"), c.gauge("xnode_identified")) == (0, 0, 1)
    # Its own word names the connection this side made, and what it has of it.
    assert out.all(SYNC) == [(back.conn, 0, 0, 5, back.seq, 0, 0, SYNC, 0, 0, 0, bytes(16))], out.frames
    back.beat(out.conn, op=BLOCKED)
    back.sync(out.conn, out.seq, 0, 0, c.run)
    c.until("xnode_syncs_exact", 1)
    time.sleep(0.3)
    assert c.gauge("xnode_links_bound") == 0
    back.beat(out.conn)
    c.until("xnode_links_bound", 1)
    # One that no longer answers is let go of by its own side, and bytes that no answer has end it.
    beats = [(t, f) for t, f in list(out.frames) if f[7] == HEARTBEAT]
    assert {f for _, f in beats[2:]} == {(back.conn, 0, 0, 0, 0, 0, 0, HEARTBEAT, 0, 0, 0, bytes(16))}, beats
    out.s.sendall(b"x")
    out.gone("a byte after the answer")
    c.says("snc: node link: bytes after the HelloAck on link 0, closing\n")
    again = c.accepts(1)
    assert struct.unpack(HELLO, again.head)[11] == out.seq + 1
    again.s.sendall(bytes(32))
    again.gone("a bad answer")
    c.says("snc: node link: a bad HelloAck on link 0, closing\n")
    c.sums(links_unbound=1, entries=1, entry_slots=2, bindings=1, syncs_sent=1)


def case_counts(c):
    out, back = c.bind(held=7)
    c.until("xnode_remote_live", 7)
    back.end(3, c.run)
    c.until("xnode_remote_live", 4)
    c.sums(ends_received=1, end_items_received=3)
    for n, run in ((0, c.run), (2, c.run + 9)):  # of none, and for another run
        back.end(n, run)
    back.raw(9)
    back.sync(out.conn, out.seq, 0, 1, c.run + 9)
    c.until("xnode_ignored_frames", 4)
    for conn, seq in ((out.conn + 1, out.seq), (out.conn, out.seq + 1)):
        back.sync(conn, seq, 0, 1, c.run)
    c.until("xnode_syncs_stale", 2)
    assert c.gauge("xnode_remote_live") == 4
    back.sync(out.conn, out.seq, 9, 2, c.run)  # it cannot have received what was never sent
    c.until("xnode_remote_live", 2)
    assert (c.gauge("xnode_sync_r_anomalies"), c.gauge("xnode_sync_correction"), c.gauge("xnode_syncs_exact")) == (1, 9, 2)
    # The link comes up anew: the count stays until the word for the new connection, and one for the old is too late.
    out.close()
    again = c.accepts(1)
    again.close()
    new = c.accepts(0)
    conn, seq = struct.unpack(HELLO, new.head)[6], struct.unpack(HELLO, new.head)[11]
    back.sync(out.conn, out.seq, 0, 50, c.run)
    c.until("xnode_syncs_stale", 3)
    assert (c.gauge("xnode_remote_live"), c.gauge("xnode_links_bound")) == (2, 0)
    back.sync(conn, seq, 0, 3, c.run)
    c.until("xnode_remote_live", 3)
    new.s.sendall(struct.pack(ANSWER, b"SNCA", 0, conn, 5, 0, bytes(6)))
    c.until("xnode_links_bound", 1)
    # Who answers is another than the word was from.
    new.close()
    c.accepts(1).close()
    new = c.accepts(0)
    conn, seq = struct.unpack(HELLO, new.head)[6], struct.unpack(HELLO, new.head)[11]
    back.sync(conn, seq, 0, 3, c.run)
    c.until("xnode_syncs_exact", 4)
    new.s.sendall(struct.pack(ANSWER, b"SNCA", 0, conn, 5, 1, bytes(6)))
    new.gone("two names")
    c.says("snc: node link: link 0: HelloAck and binding SYNC name different instances, resetting\n")
    c.sums(links_unbound=1, entries=2, entry_slots=2, bindings=2, syncs_sent=2, bind_mismatch=1)


def case_runs(c):
    out, back = c.bind(held=7)
    c.until("xnode_remote_live", 7)
    assert c.dial(run=4).head == b""
    c.says("snc: node link: refused link 0 member 0 incarnation 4: below the highest seen (5): a retired instance, or a "
           "restored data directory (raise it with --links-generation-min)\n")
    assert c.dial(run=6).head == b""
    c.says("snc: node link: refused link 0 member 0 incarnation 6 while incarnation 5 is live (two instances of one "
           "member?)\n")
    assert back.ended is None and out.ended is None
    assert (c.gauge("xnode_m_conflicts"), c.gauge("xnode_highest_incarnation")) == (2, 5)
    back.close()
    c.until("xnode_remote_live", 7)
    fc.wait(lambda: out.all(HEARTBEAT)[-1][0] == 0, "the server has no connection from it")
    new = c.dial(run=6)
    assert len(new.head) == 32
    new.beat(0)
    out.gone("the connection that the older run took")
    c.until("xnode_remote_live", 0)
    assert (c.gauge("xnode_retirements"), c.gauge("xnode_fenced"), c.gauge("xnode_highest_incarnation")) == (1, 1, 6)
    # A word about the older run's connection, held up on the way until its member was replaced, counts for nobody.
    c.accepts(1).close()
    out2 = c.accepts(0)
    conn, seq = struct.unpack(HELLO, out2.head)[6], struct.unpack(HELLO, out2.head)[11]
    new.sync(out.conn, out.seq, 0, 50, c.run)
    c.until("xnode_syncs_stale", 1)
    assert c.gauge("xnode_remote_live") == 0
    out2.s.sendall(struct.pack(ANSWER, b"SNCA", 0, conn, 5, 0, bytes(6)))
    out2.gone("an answer of the older run")
    # Silent for long enough, a run that still has its connection gives way too.
    new.quiet()
    time.sleep(0.8)
    late = time.time()
    while not (w := c.dial(run=7)).head:
        assert time.time() - late < 2, c.text()
        time.sleep(0.02)
    new.gone("the older run's connection")
    assert new.ended - late < 1.5
    c.until("xnode_highest_incarnation", 7)


def case_moved(c):
    out = c.accepts(0)
    h = struct.unpack(HELLO, out.head)
    c.crc, c.run = h[3], h[7]
    out.s.sendall(struct.pack(ANSWER, b"SNCA", 0, h[6], 5, 0, bytes(6)))
    other = c.dial(run=8, member=1)
    other.beat(0)
    since = time.time()
    out.gone("the member that does not talk")
    assert out.ended - since > 0.9, out.ended - since
    new = c.accepts(1)
    c.until("xnode_steers", 1)
    conn, seq = struct.unpack(HELLO, new.head)[6], struct.unpack(HELLO, new.head)[11]
    new.s.sendall(struct.pack(ANSWER, b"SNCA", 0, conn, 8, 1, bytes(6)))
    other.beat(conn)
    other.sync(conn, seq, 0, 2, c.run)
    c.until("xnode_links_bound", 1)
    second = c.dial(run=8, member=1, seq=2)
    assert len(second.head) == 32
    other.gone("the first connection of that member")
    second.beat(conn)
    fc.wait(lambda: [f[0] for f in new.all(SYNC)] == [other.conn, second.conn], "the word on the second connection")
    assert c.gauge("xnode_remote_live") == 2


def case_silent(c):
    stranger = socket.create_connection(("127.0.0.1", c.link), 5)
    since = time.time()
    with contextlib.suppress(ConnectionResetError):
        assert stranger.recv(1) == b""
    assert 0.9 < time.time() - since < 2.5
    out, back = c.bind()
    back.quiet()
    since = time.time()
    back.gone("the silent connection")
    assert back.ended - since > 0.9
    assert out.ended is None and c.gauge("xnode_silence_closes") == 2
    # Who took this side's connection shows that it has another one, or none.
    back = c.dial(seq=2)
    back.beat(out.conn + 1)
    since = time.time()
    out.gone("the connection that is not seen")
    assert out.ended - since > 0.9
    c.until("xnode_out_resets", 1)
    assert c.gauge("xnode_silence_closes") == 2


def case_let_go(c):
    def line(why, debt, run=5, member=0):
        c.says(f"snc: node link: link 0 member {member} incarnation {run} quarantined ({why} for T_release), debt {debt}\n")

    out, back = c.bind(held=7)
    back.beat(out.conn, op=BLOCKED)
    since = time.time()
    c.until("xnode_debt", 7)
    assert time.time() - since > 2.8 and c.gauge("xnode_remote_live") == 0
    line("blocked", 7)
    out.gone("the connection to a blocked member")
    c.until("xnode_quarantine_out_resets", 1)
    back.end(2, c.run)
    c.until("xnode_debt", 5)
    # Back: what it says it has counts again, and so does its debt once the link is bound.
    back.beat(0)
    c.accepts(1).close()
    out = c.accepts(0)
    conn, seq = struct.unpack(HELLO, out.head)[6], struct.unpack(HELLO, out.head)[11]
    out.s.sendall(struct.pack(ANSWER, b"SNCA", 0, conn, 5, 0, bytes(6)))
    back.beat(conn)
    back.sync(conn, seq, 0, 4, c.run)
    c.until("xnode_remote_live", 4)
    assert (c.gauge("xnode_debt"), c.gauge("xnode_entries_quarantined")) == (0, 0)
    c.peers[0].close()
    c.peers[1].close()
    out.close()  # and nobody takes the next one
    c.until("xnode_debt", 4)
    line("not bound", 4)
    back.close()
    other = c.dial(run=2, member=1)
    other.beat(0)
    other.close()
    c.until("xnode_entries_quarantined", 2)
    line("its In side down", 0, 2, 1)
    assert [c.gauge(f"xnode_q_{w}") for w in ("blocked", "not_bound", "in_down")] == [1, 1, 1]
    c.sums(links_unbound=1, entries=2, entry_slots=2, bindings=2, syncs_sent=2, quarantines=3)


def case_port(c):
    with socket.create_server(("127.0.0.1", c.link)):
        c.start()
        c.says(f"snc: node link: cannot listen on 127.0.0.1:{c.link} (Address already in use), retrying\n")
        c.accepts(shard=1)
        assert all(w.to[1] == 1 for w in c.waiting)
        for p in c.peers:
            p.settimeout(0.7)
            with contextlib.suppress(TimeoutError):
                while True:
                    assert struct.unpack(HELLO, Wire(p.accept()[0], 48).head)[2] == 1
    c.accepts(0, timeout=3)
    assert c.text().count("cannot listen on") == 1


def case_waits(c):
    out, back = c.bind()
    a = rr.Client(c.port)
    x = a.create(5)
    said = lambda: out.all(HEARTBEAT)[-1][4]
    time.sleep(0.3)
    assert said() == 0
    c.standby.send_signal(signal.SIGSTOP)
    since = time.time()
    threading.Thread(target=rr.Client(c.port).ask, args=(rr.EXEC, rr.DEPOSIT, x, rr.amount(1)), daemon=True).start()
    fc.wait(lambda: said() == BLOCKED, "the word that it is blocked", 3)
    assert time.time() - since > 0.9 and c.gauge("xnode_blocked") == 1
    c.standby.send_signal(signal.SIGCONT)
    fc.wait(lambda: said() == 0, "the word that it is not")
    assert (c.gauge("xnode_blocked"), c.gauge("xnode_block_leaves"), c.gauge("xnode_incarnation")) == (0, 0, c.run)
    assert out.ended is None and back.ended is None


def case_alone(c):
    out, back = c.bind()
    ours = "snc: shard 0: blocked for T_block (no standby acknowledging), leaving the node links\n"
    assert out.all(HEARTBEAT)[-1][4] & BLOCKED and ours not in c.text()
    out.gone("the links of a blocked primary")
    back.gone("the other way")
    c.says(ours)
    with contextlib.suppress(OSError):
        socket.create_connection(("127.0.0.1", c.link), 5)
        raise AssertionError("it still listens")
    assert (c.gauge("xnode_blocked"), c.gauge("xnode_left"), c.gauge("xnode_block_leaves")) == (1, 1, 1)
    assert (c.gauge("xnode_incarnation"), c.gauge("xnode_highest_incarnation")) == (0, 5)
    c.says("snc: shard 0: unblocked, rejoining the node links as a new instance\n", 10)
    was = c.run
    fc.wait(lambda: (c.meet(0) and c.run > was), "a new run")
    assert (c.gauge("xnode_blocked"), c.gauge("xnode_left"), c.gauge("xnode_rejoins")) == (0, 0, 1)


def case_promoted(c):
    old = Server(tempfile.mkdtemp(dir=c.work), "--data-dir", f"{c.work}/old", "--replica-of", f"127.0.0.1:{c.dead}",
                 "--replica-timeout-ms", "0", "--xnode-block-ms", "30000",
                 auth=c.auth)
    try:
        old.start()
        uuid = re.search(r"space uuid (\w+)", old.text())[1]
        c.more = ("--data-dir", f"{c.work}/d", "--space-uuid", uuid, "--standby", str(c.dead))
        c.start()
        old.until("xnode_blocked", 0)
    except BaseException:
        print(old.text()[-2000:])
        raise
    finally:
        old.stop()
    time.sleep(0.3)
    for p in c.peers:
        p.settimeout(0.1)
        with contextlib.suppress(TimeoutError):
            p.accept()
            raise AssertionError("a standby dials")
    with contextlib.suppress(OSError):
        socket.create_connection(("127.0.0.1", c.link), 5)
        raise AssertionError("a standby listens")
    fc.wait(lambda: fc.ask(c.admin, "PROMOTE") == "OK", "OK")
    c.bind()


def case_fenced(c):
    with socket.create_server(("127.0.0.1", c.dead)) as s:
        out, back = c.bind()
        for_ever = Wire(s.accept()[0], 56)
        for_ever.s.sendall(struct.pack("<8sIIQQ", for_ever.head[:8], 3, 0, 1, int(c.auth.args[-1], 16)))
        out.gone("the links of a primary that was replaced")
        back.gone("the other way")
        c.says("snc: shard 0: fenced (a newer primary exists), leaving the data plane\n")
        with contextlib.suppress(OSError):
            socket.create_connection(("127.0.0.1", c.link), 5)
            raise AssertionError("it still listens")
        for_ever.close()


def case_number(c):
    for s in 0, 1:
        c.says(f"snc: shard {s}: no links incarnation generation: node links stay closed\n")
    assert c.text().count(f"snc: links generation: {c.work}/gen is exhausted\n") == 2, c.text()
    c.sums(hb_ms=70, dead_ms=900, release_ms=3100, block_ms=2100)
    with contextlib.suppress(OSError):
        socket.create_connection(("127.0.0.1", c.link), 5)
        raise AssertionError("it listens")


def case_off(c):
    assert "snc: SNC_XNODE_ACCOUNTING=off overrides cross-node accounting\n" in c.text()
    w = c.accepts()
    h = struct.unpack(HELLO, w.head)
    c.crc = h[3]
    assert h[9] == 0 and c.gauge("xnode_accounting") == 0
    c.until("xnode_links_bound", 1)
    assert c.dial().head == b""
    c.says("member 0: cross-node accounting on there, off here (SNC_XNODE_ACCOUNTING must match on every node)\n")
    back = c.dial(flags=0)
    assert len(back.head) == 32
    back.sync(h[6], h[11], 0, 7, h[7])
    back.end(1, h[7])
    time.sleep(0.3)
    assert (c.gauge("xnode_remote_live"), c.gauge("xnode_ends_received"), c.gauge("xnode_ignored_frames")) == (0, 0, 0)
    assert w.all(SYNC) == []


if __name__ == "__main__":
    cases = {n[5:]: f for n, f in globals().items() if n.startswith("case_")}
    for name in ONLY or cases:
        with tempfile.TemporaryDirectory(prefix="snc-bytes-") as work:
            dead, = free_ports(1, span=2)
            pair = ["--data-dir", f"{work}/d", "--replica-of", f"127.0.0.1:{dead}", "--replica-timeout-ms"]
            more = {"alone": [*pair, "4000", "--accept-acked-write-loss"], "waits": [*pair, "0", "--xnode-block-ms", "30000"],
                    "fenced": [*pair, "0", "--xnode-block-ms", "30000"],
                    "number": ["--links-generation-min", str(2**64 - 1), "--xnode-hb-ms", "70", "--xnode-dead-ms", "900",
                               "--xnode-release-ms", "3100", "--xnode-block-ms", "2100"]}.get(name, [])
            c = Server(work, *more, env={"SNC_XNODE_ACCOUNTING": "off"} if name == "off" else {})
            c.dead = dead
            try:
                if name not in ("port", "promoted"):
                    c.start()
                if name == "waits":
                    c.keep_standby(dead)
                cases[name](c)
            except BaseException:
                if c.p:
                    print(c.text()[-3000:])
                raise
            finally:
                c.stop()
        print(f"  {name}: right", flush=True)
    print("test_link_bytes: OK")
