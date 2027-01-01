#!/usr/bin/env python3
"""The two-copy rule: under --witness an OK means two copies hold the write (docs/AFR_TWO_COPY_BUILD_PLAN.md).
What STATUS says (min_copies, achievable, writes_waiting, reduced):
s1   witness pair: ha through steady writes; standby killed: wait; ha once it is back;
s2   the same at --replica-timeout-ms 0, waiting through the catch-up;
s5   static pair, timeout 0 (waits) and with --accept-acked-write-loss (one copy is what it asks for);
s6   one node, with and without --data-dir;
s7   link loss: never ha beside live=0.
s8   --report-ms.
A write waits, another object's reads go on, and each write counts once when it is answered:
t1   standby killed, then back;
t2   failover, until the old primary rejoins;
t3   both nodes down, the primary back alone (--resume-single-copy);
t4   standby stopped (SIGSTOP), its link cut, and its disk standing still while it reads no more (AFR-R-15);
t5   --witness without --replica-of is refused, primary and standby;
t6   witness majority lost: a before NOT READY is on record, reads stop; b after, reads go on;
t7   the primary dies with a write waiting: a after NOT READY, no promotion; b before, with the link cut: the promoted
     node has every acknowledged write, and the resend of the waiting one waits and counts once; c after NOT READY and
     restarted alone: the resend of the write it recovered waits; d the same with more shards, the session on a new one;
t8   timeouts and resends of one waiting write in a session;
t9   checkpoints and a seed finish while a write waits, and the waiting writes reach the standby from disk;
t10  two groups: one waits, the other answers; transfers both ways and a slot move finish after the rejoin;
t11  a primary cut off with more than 1,024 follow-ups on a shard answers every request E_STALE, never a refusal that
     has a client send it as a new one; a deposit and a create asked of the new primary are applied once
     (docs/AFR_STALE_REFUSAL.md).
Usage: test_two_copy.py BUILD_DIR [TEST ...]"""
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
import test_health as th
from witness_state import authority_id, lease_authority

START = 1000000
E_OVERLOADED = 9
KEYS = ("min_copies", "achievable", "writes_waiting", "reduced")


def shown(adm):
    f = th.fields(th.ask(adm, "STATUS", 2)[0])
    return tuple(f.get(k) for k in KEYS)


def until(adm, want, what, timeout=30):
    """Waits for `want`; None in it matches any value."""
    end = time.time() + timeout
    while True:
        got = shown(adm)
        if all(w is None or w == g for w, g in zip(want, got)):
            return got
        assert time.time() < end, f"{what}: STATUS {got}, wanted {want}"
        time.sleep(0.02)


class Request(threading.Thread):
    """One request on its own connection, waiting up to 120 s for its answer; sent again only after E_STALE."""

    def __init__(self, port, oid, op, args):
        super().__init__(daemon=True)
        self.call, self.status = (port, oid, op, args, 120), None
        self.start()

    def run(self):
        while (st := once(*self.call)) == fc.E_STALE:  # not run
            time.sleep(0.02)
        self.status = st


def Deposit(port, oid):
    return Request(port, oid, fc.OP_DEPOSIT, struct.pack("<qQ", 1, 0))


def Transfer(port, src, dst, cents):
    return Request(port, src, fc.OP_TRANSFER, fc.oid_bytes(dst) + struct.pack("<qQ", cents, 1))


def live(pr):
    return th.fields(th.ask(pr.adm[0], "STATUS", 2)[0]).get("live")


def kill(node):
    node.signal(signal.SIGKILL)
    node.p.wait()


def standby(pr, *extra):
    pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1] + list(extra))
    assert th.wait_port(pr.adm[1], 30, pr.nodes[1]), pr.nodes[1].text()


def once(port, oid, op=fc.OP_GET_BALANCE, args=b"", timeout=1.0):
    """One request's status, None if unanswered."""
    try:
        return fc.request_once(port, 1, op, fc.oid_bytes(oid), args, timeout)[0]
    except (OSError, RuntimeError):
        return None


def waiting(port, adm, oid, writes, other, seconds=4):
    """For `seconds`: no answer to any of `writes`; `other` is readable, `oid` is not; STATUS says so."""
    until(adm, ("2", "wait", None, "1"), "writes waiting")
    fc.wait(lambda: int(shown(adm)[2]) >= len(writes), "the writes held")
    end = time.time() + seconds
    reads = 0
    while time.time() < end:
        assert all(d.status is None for d in writes), [d.status for d in writes]
        reads += once(port, other) == fc.OK
        time.sleep(0.1)
    assert reads > 10 * seconds // 2, f"{reads} reads in {seconds} s"
    assert once(port, oid) is None, "a read of the changed object did not wait"


def answered(writes, port, oid, balance, timeout=60):
    end = time.time() + timeout
    for d in writes:
        d.join(max(0.1, end - time.time()))
        assert d.status == fc.OK, d.status
    assert fc.balance(port, oid) == (fc.OK, balance), (fc.balance(port, oid), balance)


def accounts(port):
    return fc.create_here(port), fc.create_here(port)


def recorded(pr, i=0, since=0):
    """The primary has processed the witnesses' answer to NOT READY, and it is on record. A pair whose standby was
    slow to come up has an older one in its log, followed by a READY."""
    def newest():
        told = [x for x in list(pr.nodes[i].lines)[since:] if re.search("NOT READY recorded|standby back in sync", x)]
        return told and "NOT READY recorded" in told[-1]
    fc.wait(newest, "NOT READY recorded")
    assert pr.state()[3], pr.state()


def s1():
    pr = th.Pair()
    try:
        oid = fc.create_here(pr.cli[0])
        until(pr.adm[0], ("2", "ha", None, "0"), "pair up")
        until(pr.adm[1], ("2", "wait", "0", "0"), "standby proven")
        stop = threading.Event()

        def load():
            while not stop.is_set():
                assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        t = threading.Thread(target=load)
        t.start()
        try:
            for _ in range(200):
                got = shown(pr.adm[0])
                assert got[:2] + got[3:] == ("2", "ha", "0"), got
        finally:
            stop.set()
            t.join()
        print("s1: witness pair: ha and not reduced in 200 STATUS answers under load")
    finally:
        pr.stop()


def s2():
    pr = th.Pair(extra=("--replica-timeout-ms", "0", "--replica-retain-mib", "0"))
    try:
        oid = fc.create_here(pr.cli[0])
        until(pr.adm[0], ("2", "ha", "0", "0"), "pair up")
        assert th.ask(pr.adm[0], "DEBUG CATCHUP-STALL 1")[0] == "OK"
        kill(pr.nodes[1])
        d = Deposit(pr.cli[0], oid)
        until(pr.adm[0], ("2", "wait", "1", "1"), "one write waiting")
        standby(pr)
        fc.wait(lambda: live(pr) == "2", "the standby links")
        end = time.time() + 2
        while time.time() < end:
            got = shown(pr.adm[0])
            assert got == ("2", "wait", "1", "1"), f"catch-up held, STATUS {got}"
        assert th.ask(pr.adm[0], "DEBUG CATCHUP-STALL 0")[0] == "OK"
        until(pr.adm[0], ("2", "ha", "0", "0"), "standby back")
        d.join(10)
        assert d.status == fc.OK, d.status
        print("s2: timeout 0: achievable=wait writes_waiting=1, also while catch-up is held, then ha and the write's OK")
    finally:
        pr.stop()


def t1():
    pr = th.Pair()
    try:
        oid, other = accounts(pr.cli[0])
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        until(pr.adm[0], ("2", "ha", "0", "0"), "pair up")
        kill(pr.nodes[1])
        writes = [Deposit(pr.cli[0], oid) for _ in range(3)]
        waiting(pr.cli[0], pr.adm[0], oid, writes, other, 12)
        standby(pr)
        answered(writes, pr.cli[0], oid, START + 4)
        until(pr.adm[0], ("2", "ha", "0", "0"), "standby back")
        print("t1: standby killed: 3 deposits wait 12 s, reads go on, all answered OK once it is back, balance exact")
    finally:
        pr.stop()


def t2():
    pr = th.Pair()
    try:
        oid, other = accounts(pr.cli[0])
        kill(pr.nodes[0])
        assert pr.wait_promoted(20), pr.nodes[1].text()
        writes = [Deposit(pr.cli[1], oid) for _ in range(3)]
        waiting(pr.cli[1], pr.adm[1], oid, writes, other, 12)
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        answered(writes, pr.cli[1], oid, START + 3)
        until(pr.adm[1], ("2", "ha", "0", "0"), "old primary back")
        until(pr.adm[0], ("2", "wait", "0", "0"), "old primary proven")
        print("t2: failover: the promoted node answers no write until the old primary is back, then all three")
    finally:
        pr.stop()


def t3():
    pr = th.Pair()
    try:
        oid, other = accounts(pr.cli[0])
        kill(pr.nodes[1])
        kill(pr.nodes[0])
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0] + ["--resume-single-copy", "0"])
        assert th.wait_port(pr.cli[0], 30, pr.nodes[0]), pr.nodes[0].text()
        writes = [Deposit(pr.cli[0], oid)]
        waiting(pr.cli[0], pr.adm[0], oid, writes, other)
        shutil.rmtree(f"{pr.work}/n1")
        standby(pr, "--seed-from", f"pair-0@127.0.0.1:{pr.b + 70}")
        answered(writes, pr.cli[0], oid, START + 1)
        until(pr.adm[0], ("2", "ha", "0", "0"), "seeded standby")
        print("t3: --resume-single-copy serves reads; the write is answered once a cleared standby has seeded")
    finally:
        pr.stop()


def stall_writes(work):
    so = f"{work}/stall.so"
    subprocess.run(["cc", "-shared", "-fPIC", "-o", so,
                    os.path.join(os.path.dirname(os.path.abspath(__file__)), "stall_writes.c")], check=True)
    return so


def t4():
    for how in ("stopped", "cut", "without a disk"):
        pr = th.Pair(proxied=how == "cut")
        stall = f"{pr.work}/STALL"
        try:
            if how == "without a disk":
                kill(pr.nodes[1])
                os.environ.update(LD_PRELOAD=stall_writes(pr.work), STALL=stall)
                try:
                    standby(pr, "--wal-buffer-budget-bytes", "1")
                finally:
                    del os.environ["LD_PRELOAD"], os.environ["STALL"]
                until(pr.adm[0], ("2", "ha", "0", "0"), "the standby is back")
                assert pr.wait_ready(30), pr.state()
            oid, other = accounts(pr.cli[0])
            since = len(pr.nodes[0].lines)
            if how == "stopped":
                pr.nodes[1].signal(signal.SIGSTOP)
            elif how == "cut":
                for p in pr.proxies[3:5]:
                    p.cut()
            else:
                open(stall, "w").close()
            writes = [Deposit(pr.cli[0], oid)]
            recorded(pr, since=since)
            waiting(pr.cli[0], pr.adm[0], oid, writes, other)
            if how == "stopped":
                pr.nodes[1].signal(signal.SIGCONT)
            elif how == "cut":
                for p in pr.proxies[3:5]:
                    p.heal()
            else:
                os.remove(stall)
            answered(writes, pr.cli[0], oid, START + 1)
            until(pr.adm[0], ("2", "ha", "0", "0"), f"standby {how}, back")
        finally:
            pr.stop()
    print("t4: standby hung with its socket open, link cut, and its disk standing still: declared down, the write waits, then OK")


def t5():
    c = Static()
    try:
        for extra in ([], ["--standby", c.b + 20]):
            p = c.proc([f"{th.BUILD}/snc_server", "--data-dir", f"{c.work}/n", "--port", c.b, "--witness", c.at] +
                       c.auth + extra)
            assert p.p.wait(20) == 2, p.text()
            assert p.wait_for("--witness needs --replica-of", 5), p.text()
            assert not os.path.exists(f"{c.work}/n"), "a refused start created its directory"
        print("t5: --witness without --replica-of: exit 2, as a primary and as a standby")
    finally:
        c.stop()


def majority_lost(pr):
    for w in pr.w[:2]:
        kill(w)


def majority_back(pr):
    for i in (0, 1):
        args = pr.w[i].args
        pr.w[i] = th.Proc(args[:args.index("--new-state")])


def t6a():
    pr = th.Pair()
    try:
        oid, other = accounts(pr.cli[0])
        assert not pr.state()[3], pr.state()
        majority_lost(pr)
        kill(pr.nodes[1])
        end = time.time() + 20
        while once(pr.cli[0], other) != fc.E_STALE:
            assert time.time() < end, "reads never stopped"
            time.sleep(0.05)
        end = time.time() + 4
        while time.time() < end:
            got = once(pr.cli[0], other), once(pr.cli[0], oid, fc.OP_DEPOSIT, struct.pack("<qQ", 1, 0))
            assert got == (fc.E_STALE, fc.E_STALE), got
            time.sleep(0.1)
        assert shown(pr.adm[0])[1] == "wait", shown(pr.adm[0])
        majority_back(pr)
        standby(pr)
        until(pr.adm[0], ("2", "ha", "0", "0"), "both back", 60)
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        assert fc.balance(pr.cli[0], oid) == (fc.OK, START + 1)
        print("t6a: majority lost, then the standby: every request E_STALE, none applied; both back: OK")
    finally:
        pr.stop()


def t6b():
    pr = th.Pair()
    try:
        oid, other = accounts(pr.cli[0])
        kill(pr.nodes[1])
        writes = [Deposit(pr.cli[0], oid)]
        recorded(pr)
        majority_lost(pr)
        waiting(pr.cli[0], pr.adm[0], oid, writes, other, 6)
        majority_back(pr)
        standby(pr)
        answered(writes, pr.cli[0], oid, START + 1)
        assert pr.wait_ready(30), pr.state()
        print("t6b: standby lost, NOT READY recorded and heard, then the majority lost: reads go on, no OK; both back: OK")
    finally:
        pr.stop()


class Session:
    """Sequenced deposits (docs/RETRIES.md) in one session."""

    def __init__(self, port):
        st, _, self.id, _ = fc.request(port, 7, 0)
        assert st == fc.OK, st

    def deposit(self, port, oid, seq, timeout=5.0):
        """(status, replayed), None if unanswered; E_STALE and E_STANDBY are sent again."""
        end = time.time() + timeout
        body = self.id + struct.pack("<QqQ", seq, 1, 0)
        while time.time() < end:
            try:
                with socket.create_connection(("127.0.0.1", port), timeout) as s:
                    s.settimeout(max(0.1, end - time.time()))
                    s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(body), 1, 4, 0, fc.OP_DEPOSIT, 0, 1,
                                          fc.oid_bytes(oid), 0) + body)
                    h = b""
                    while len(h) < 48:
                        c = s.recv(4096)
                        if not c:
                            raise OSError("closed")
                        h += c
            except OSError:
                time.sleep(0.05)
                continue
            _, _, flags, status = struct.unpack_from("<IBBH", h, 0)
            if status not in (fc.E_STALE, 11):
                return status, bool(flags & 4)
            time.sleep(0.05)
        return None


def t7a():
    pr = th.Pair()
    try:
        oid, _ = accounts(pr.cli[0])
        s = Session(pr.cli[0])
        assert s.deposit(pr.cli[0], oid, 1) == (fc.OK, False)
        kill(pr.nodes[1])
        assert s.deposit(pr.cli[0], oid, 2, 2) is None
        recorded(pr)
        kill(pr.nodes[0])
        standby(pr)
        end = time.time() + 5
        while time.time() < end:
            assert pr.state()[1:] == (0, 0, True), pr.state()
            assert th.fields(th.ask(pr.adm[1], "HEALTH")[0]).get("role") in (None, "s")
            time.sleep(0.1)
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        assert th.wait_port(pr.cli[0], 30, pr.nodes[0]), pr.nodes[0].text()
        assert s.deposit(pr.cli[0], oid, 2, 30) == (fc.OK, True)
        assert fc.balance(pr.cli[0], oid) == (fc.OK, START + 2)
        print("t7a: primary killed while a write waits under NOT READY: no promotion; restarted, the resend is "
              "answered from the session, applied once")
    finally:
        pr.stop()


def t7c(ckpt=False):
    pr = th.Pair(extra=("--checkpoint-s", "1") if ckpt else ())
    try:
        oid, other = accounts(pr.cli[0])
        s = Session(pr.cli[0])
        assert s.deposit(pr.cli[0], oid, 1) == (fc.OK, False)
        kill(pr.nodes[1])
        assert s.deposit(pr.cli[0], oid, 2, 3) is None
        recorded(pr)
        if ckpt:  # the second to finish from here began after the write
            done = int(th.fields(th.ask(pr.adm[0], "HEALTH")[0])["ckpt_done"])
            fc.wait(lambda: int(th.fields(th.ask(pr.adm[0], "HEALTH")[0])["ckpt_done"]) >= done + 2, "a checkpoint")
        kill(pr.nodes[0])
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0] + ["--resume-single-copy", "0"])
        assert th.wait_port(pr.cli[0], 30, pr.nodes[0]), pr.nodes[0].text()
        recorded(pr)
        assert s.deposit(pr.cli[0], oid, 2, 3) is None
        assert once(pr.cli[0], other) == fc.OK
        assert fc.balance(pr.cli[0], oid) == (fc.OK, START + 2)  # a read shows it, and proves no second copy
        standby(pr)
        assert s.deposit(pr.cli[0], oid, 2, 60) == (fc.OK, True)
        assert fc.balance(pr.cli[0], oid) == (fc.OK, START + 2)
        print(f"t7c: restarted alone with a waiting write{', checkpoints on' if ckpt else ''}: its resend waits for the "
              "standby, and it is applied once")
    finally:
        pr.stop()


def t7c_ckpt():
    t7c(ckpt=True)


def t7d(shards=4):
    """The primary comes back alone with another shard count: only a standby seeded after that is a second copy."""
    pr = th.Pair()
    try:
        # Accounts and sessions on both shards, so a lowered count drops a stream that holds some of them.
        pairs = [(Session(pr.cli[0] + k % 2), fc.create_here(pr.cli[0] + k % 2), pr.cli[0] + k % 2) for k in range(16)]
        start = fc.balance(pr.cli[0], pairs[0][1])[1]
        for s, oid, port in pairs:
            assert s.deposit(port, oid, 1) == (fc.OK, False)
        kill(pr.nodes[1])
        for s, oid, port in pairs:
            assert s.deposit(port, oid, 2, 0.3) is None
        recorded(pr)

        def alone():
            kill(pr.nodes[0])
            pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0] +
                                  ["--resume-single-copy", "0", "--shards", str(shards)])
            assert pr.nodes[0].wait_for("snc_server shards=", 30), pr.nodes[0].text()

        def resend(wait):
            got = [s.deposit(pr.cli[0] + k, oid, 2, wait) for s, oid, _ in pairs for k in range(shards)]
            assert not any(r and r[0] == fc.OK for r in got), got
            return got

        alone()
        recorded(pr)
        # A session that moved with its account to a shard that has logged nothing: applied, answer not ready.
        moved = [i for i, r in enumerate(resend(0.5)) if r == (E_OVERLOADED, True)]
        assert bool(moved) == (shards > 2), moved
        # Neither a standby that stopped before the change nor a cleared one counts, also after one more restart.
        for again, wipe in ((False, False), (True, False), (False, True)):
            if again:
                alone()
            if wipe:
                shutil.rmtree(f"{pr.work}/n1")
            since = len(pr.nodes[0].lines)
            standby(pr, "--shards", str(shards))
            assert pr.nodes[0].wait_for("standby refused shard .*reseed it", 20, since), pr.nodes[0].text()
            time.sleep(1.5)
            resend(0.1)
            assert pr.state()[3], pr.state()
            if not wipe:
                kill(pr.nodes[1])
        # A primary restarted beside the refused standby holds itself; the runbook's way out (REPLICATION.md, step 3).
        kill(pr.nodes[0])
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0] + ["--shards", str(shards)])
        assert pr.nodes[0].p.wait(20) == 10, pr.nodes[0].text()
        kill(pr.nodes[1])
        os.unlink(f"{pr.work}/n0/ha-hold")
        alone()
        shutil.rmtree(f"{pr.work}/n1")
        standby(pr, "--shards", str(shards), "--seed-from", f"pair-0@127.0.0.1:{pr.b + 70}")
        until(pr.adm[0], ("2", "ha", "0", "0"), "seeded standby")
        for i in moved:
            s, oid, _ = pairs[i // shards]
            assert s.deposit(pr.cli[0] + i % shards, oid, 2) == (fc.OK, True)
        for _, oid, _ in pairs:
            assert fc.balance(pr.cli[0], oid) == (fc.OK, start + 2)
        assert pr.wait_ready(20), pr.state()
        kill(pr.nodes[0])
        assert pr.wait_promoted(20), pr.nodes[1].text()
        for _, oid, _ in pairs:
            assert fc.balance(pr.cli[1], oid) == (fc.OK, start + 2)
        print(f"t7d: restarted alone with 2 -> {shards} shards: a lagging or cleared standby is refused and no resend gets "
              f"OK ({len(moved)} on new shards) until one is seeded; each applied once, and all there after a failover")
    finally:
        pr.stop()


def t7d_fewer():
    t7d(1)


def t7b():
    pr = th.Pair(proxied=True, extra=("--replica-timeout-ms", "5000"))
    try:
        oid, _ = accounts(pr.cli[0])
        s = Session(pr.cli[0])
        for seq in range(1, 6):
            assert s.deposit(pr.cli[0], oid, seq) == (fc.OK, False)
        until(pr.adm[1], ("2", "wait", "0", "0"), "standby proven")
        for p in pr.proxies[3:5]:
            p.cut()
        assert s.deposit(pr.cli[0], oid, 6, 0.5) is None
        assert not pr.state()[3], pr.state()
        kill(pr.nodes[0])
        assert pr.wait_promoted(20), pr.nodes[1].text()
        assert fc.balance(pr.cli[1], oid) == (fc.OK, START + 5)
        assert s.deposit(pr.cli[1], oid, 5, 2) is None  # held here; nothing proves the copy node 0 had
        assert s.deposit(pr.cli[1], oid, 6, 2) is None
        for p in pr.proxies[3:5]:
            p.heal()
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        assert s.deposit(pr.cli[1], oid, 6, 60) == (fc.OK, True)
        assert fc.balance(pr.cli[1], oid) == (fc.OK, START + 6)
        print("t7b: link cut and primary killed under READY: promoted with every acknowledged deposit; the pending "
              "one, resent, waits for the second copy and is applied once")
    finally:
        pr.stop()


def t8():
    pr = th.Pair()
    try:
        oid, _ = accounts(pr.cli[0])
        s = Session(pr.cli[0])
        kill(pr.nodes[1])
        for _ in range(3):
            assert s.deposit(pr.cli[0], oid, 1, 1) is None
        standby(pr)
        assert s.deposit(pr.cli[0], oid, 1, 30) == (fc.OK, True)
        assert fc.balance(pr.cli[0], oid) == (fc.OK, START + 1)
        print("t8: three timeouts and resends of one waiting deposit: none answered early, applied once")
    finally:
        pr.stop()


def t9():
    pr = th.Pair(proxied=True, extra=("--replica-retain-mib", "0", "--checkpoint-s", "1"))
    try:
        oid, other = accounts(pr.cli[0])
        until(pr.adm[0], ("2", "ha", "0", "0"), "pair up")
        kill(pr.nodes[1])
        writes = [Deposit(pr.cli[0], oid)]
        recorded(pr)

        def ckpts():
            return int(th.fields(th.ask(pr.adm[0], "RESOURCES", 3)[0])["ckpts"])
        n0 = ckpts()
        waiting(pr.cli[0], pr.adm[0], oid, writes, other)
        n1 = ckpts()
        assert n1 > n0, (n0, n1)
        shutil.rmtree(f"{pr.work}/n1")
        assert th.ask(pr.adm[0], "DEBUG CATCHUP-STALL 1")[0] == "OK"
        for p in pr.proxies[3:5]:  # the replication links: the standby is seeded but cannot link
            p.cut()
        pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1] +
                              ["--seed-from", f"pair-0@127.0.0.1:{pr.b + 70}"])
        assert pr.nodes[0].wait_for(r"seed of checkpoint \d+ sent", 30), pr.nodes[0].text()
        assert th.wait_port(pr.adm[1], 30, pr.nodes[1]), pr.nodes[1].text()
        assert live(pr) == "0", "linked before the write after the seed"
        late = []  # in no seed file, and all but the newest dropped from memory: catch-up must read them from disk
        for n in range(2, 6):
            late.append(Deposit(pr.cli[0], oid))
            fc.wait(lambda: int(shown(pr.adm[0])[2]) >= n, "the writes held")
            time.sleep(0.05)
        for p in pr.proxies[3:5]:
            p.heal()
        fc.wait(lambda: live(pr) == "2" or pr.nodes[1].p.poll() is not None, "the seeded standby links")
        assert pr.nodes[1].p.poll() is None, pr.nodes[1].text()
        end = time.time() + 3
        while time.time() < end:
            assert all(d.status is None for d in late) and shown(pr.adm[0])[1] == "wait", shown(pr.adm[0])
            time.sleep(0.05)
        first = writes[0].status
        assert th.ask(pr.adm[0], "DEBUG CATCHUP-STALL 0")[0] == "OK"
        answered(writes + late, pr.cli[0], oid, START + 5)
        assert pr.wait_ready(30), pr.state()
        kill(pr.nodes[0])
        assert pr.wait_promoted(20), pr.nodes[1].text()
        assert fc.balance(pr.cli[1], oid) == (fc.OK, START + 5)
        print(f"t9: while a write waits: {n1 - n0} checkpoints and a seed finish; the writes after the seed wait "
              f"for catch-up (the first was {'answered from the seed' if first == fc.OK else 'waiting too'}); "
              "all are on the standby once promoted")
    finally:
        pr.stop()


def t10():
    work = tempfile.mkdtemp(prefix="snc-twocopy-")
    c = fc.Cluster(work, ha=True, async_replica=False)
    try:
        for g in (0, 1):
            fc.wait(lambda: (fc.ha_state(c, g) or (0, 0, True))[2] is False, f"group {g} READY")
        a, b = c.client[1], c.client[3]
        oid, other = accounts(a)
        near, far = accounts(b)
        while True:
            (moved, *_), slot = c.create(1, 1, in_slot=1)
            if fc.owner_primary(c, slot) == 1:
                break
        c.kill(2)
        writes = [Deposit(a, oid)]
        waiting(a, c.admin[1], oid, writes, other)
        for n in range(1, 101):  # the other group's writes are answered throughout
            t0 = time.time()
            assert fc.deposit(b, near, 1) == fc.OK and time.time() - t0 < 1, n
        out = Transfer(b, near, oid, 7)
        back = Transfer(a, oid, far, 5)
        time.sleep(1)
        assert back.status is None, back.status
        mv = subprocess.Popen([f"{c.bin}/snc_ctl", "--control", c.control, "--placement-v2", "move",
                               str(slot), "1"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        time.sleep(4)
        assert mv.poll() is None, mv.stdout.read()
        assert writes[0].status is None and back.status is None
        c.start(2, standby_of=1)
        assert mv.wait(120) == 0, mv.stdout.read()
        done = mv.stdout.read()
        assert "DONE" in done, done
        for t in (out, back):
            t.join(30)
            assert t.status == fc.OK, t.status
        answered(writes, a, other, START)
        want = {(a, oid): START + 1 + 7 - 5, (b, near): START + 100 - 7, (b, far): START + 5}
        fc.wait(lambda: all(fc.balance(p, o) == (fc.OK, v) for (p, o), v in want.items()),
                f"balances {[(fc.balance(p, o), v) for (p, o), v in want.items()]}", 30)
        assert fc.balance(b, moved)[0] == fc.OK
        print("t10: one group waits: the other's 100 deposits each under 1 s; transfers both ways and a slot move "
              "finish after the rejoin, balances exact")
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)


class Static:
    """An authority, and nodes started by hand."""

    def __init__(self):
        self.work, self.b, self.procs = tempfile.mkdtemp(prefix="snc-twocopy-"), th.free_block(100), []
        w = self.proc(lease_authority(th.BUILD, str(self.b + 90), f"{self.work}/w"))
        assert th.wait_port(self.b + 90, 10, w), w.text()
        self.at = f"127.0.0.1:{self.b + 90}"
        self.auth = ["--lease-authority", authority_id(th.BUILD, self.at)]

    def proc(self, args):
        self.procs.append(th.Proc([str(a) for a in args]))
        return self.procs[-1]

    def node(self, k, *extra, source="--leases", data=True):
        p = self.proc([f"{th.BUILD}/snc_server", "--shards", 2, "--objects", 10000, "--port", self.b + 10 * k,
                       "--admin-port", self.b + 40 + 10 * k] + (["--data-dir", f"{self.work}/n{k}"] if data else []) +
                      [source, self.at] + self.auth + list(extra))
        assert th.wait_port(self.b + 40 + 10 * k, 30, p), p.text()
        return p

    def stop(self):
        for p in self.procs:
            p.stop()
        shutil.rmtree(self.work, ignore_errors=True)


def static(flags, want, alone):
    c = Static()
    try:
        c.node(0, "--replica-of", f"n1@127.0.0.1:{c.b + 20}", *flags)
        uuid = th.fields(th.ask(c.b + 40, "HEALTH", 3)[0])["uuid"]
        sb = c.node(1, "--standby", c.b + 20, "--space-uuid", uuid)
        until(c.b + 40, (want, "ha", "0", "0"), "static pair up")
        until(c.b + 50, ("1", "wait", "0", "0"), "a standby naming no peer")
        oid = fc.create_here(c.b)
        kill(sb)
        Deposit(c.b, oid)
        until(c.b + 40, alone, "static standby killed")
    finally:
        c.stop()


def s5():
    static(("--replica-timeout-ms", 0), "2", ("2", "wait", "1", "1"))
    static(("--replica-timeout-ms", 500, "--accept-acked-write-loss"), "1", ("1", "local", "0", "0"))
    print("s5: static pair: timeout 0 waits; with --accept-acked-write-loss min_copies=1 and local")


def s6():
    c = Static()
    try:
        c.node(0)
        until(c.b + 40, ("1", "local", "0", "0"), "one durable node")
        c.node(1, data=False)
        until(c.b + 50, ("0", "none", "0", "0"), "one node in memory")
        print("s6: one node: local with --data-dir, none without")
    finally:
        c.stop()


def s7():
    pr = th.Pair(proxied=True, extra=("--shards", "1"))
    try:
        for _ in range(20):
            until(pr.adm[0], ("2", "ha", "0", "0"), "pair up")
            for p in pr.proxies[3:5]:
                p.cut()
            f, end = {}, time.time() + 20
            while f.get("live") != "0":
                assert time.time() < end, f"the cut link never went down: {f}"
                f = th.fields(th.ask(pr.adm[0], "STATUS", 2)[0])
            assert (f["achievable"], f["reduced"]) == ("wait", "1"), f
            for p in pr.proxies[3:5]:
                p.heal()
        print("s7: link lost 20 times: the first STATUS with live=0 says wait, reduced")
    finally:
        pr.stop()


def s8():
    """--report-ms: how the other node is, as each of them says it."""
    c, way = Static(), ("--replica-timeout-ms", 500, "--accept-acked-write-loss", "--report-ms", 50)

    def says(p, *want):
        """The newest line has every one of these."""
        def newest():
            lines = re.findall(r"^report t=(\S+) (.*)$", p.text(), re.M)
            return lines and all(re.search(w, lines[-1][1]) for w in want) and lines
        try:
            return fc.wait(newest, f"a report with {want}", 20)
        except AssertionError:
            raise AssertionError(p.text()[-600:]) from None
    try:
        pr = c.node(0, "--replica-of", f"n1@127.0.0.1:{c.b + 20}", *way)
        uuid = th.fields(th.ask(c.b + 40, "HEALTH", 3)[0])["uuid"]
        says(pr, r"^live=0 lost=0 lag=\d+ shipped_mib=0\.0 from_disk_mib=0\.0$")
        on = "--standby", c.b + 20, "--space-uuid", uuid, "--report-ms", 50
        sb = c.node(1, *on)
        says(pr, "^live=1 lost=0 lag=0 ")
        says(sb, r"^standby live=1 records=\d+$")
        for _ in range(700):
            fc.create_here(c.b)
        says(pr, r"^live=1 lost=0 lag=0 shipped_mib=0\.[1-9]")
        says(sb, r"records=7\d\d$")
        kill(sb)
        until(c.b + 40, ("1", "local", "0", "0"), "alone")
        fc.create_here(c.b)
        says(pr, "^live=0 lost=0 lag=[1-9]")
        kill(pr)
        shutil.rmtree(f"{c.work}/n1")
        pr = c.node(0, "--replica-of", f"n1@127.0.0.1:{c.b + 20}", *way)
        sb = c.node(1, *on)
        at = [float(t) for t, _ in says(pr, r"^live=1 lost=0 lag=0 shipped_mib=0\.[1-9] from_disk_mib=0\.[1-9]$")]
        late = [b - a for a, b in zip(at, at[1:])]
        assert at == sorted(at) and len(at) >= 2 and max(late) < 5 and min(late) < 0.2, late
        print("s8: --report-ms: live, lag and what was shipped, from memory and from the disk")
    finally:
        c.stop()


def sent(port, kind, op, oid, args=b"", s=None, seq=0, timeout=1.0):
    """(status, replayed, id) of one request, sequenced if a session is given; None if unanswered."""
    body = (s + struct.pack("<Q", seq) if s else b"") + args
    try:
        with socket.create_connection(("127.0.0.1", port), timeout) as c:
            c.settimeout(timeout)
            c.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(body), kind, 4 if s else 0, 0, op, 0, 1, oid, 0) + body)
            h = b""
            while len(h) < 48:
                d = c.recv(4096)
                if not d:
                    return None
                h += d
    except OSError:
        return None
    _, _, flags, status = struct.unpack_from("<IBBH", h, 0)
    return status, bool(flags & 4), h[24:40]


def backlog(pr, shard=0):
    return int(fc.wait(lambda: th.fields(th.ask(pr.adm[0], f"GAUGES {shard}", 3)[0]).get(f"s{shard}.emits_now"),
                       f"GAUGES of shard {shard}", 10))


def cut_with_backlog(pr, links=None):
    """Cuts node 0 off (or only `links`) with over 1,024 follow-ups on shard 0. A shard starts at most 1,024 exchanges,
    so it takes the other shard's too: transfers both ways. Shard 0's standby link is lost before the load, so that no
    follow-up it counts can still finish."""
    ports = (pr.cli[0], pr.cli[0] + 1)
    mine = [[fc.create_here(p) for _ in range(30)] for p in ports]
    stop = threading.Event()

    def load(port, froms, to):
        with socket.create_connection(("127.0.0.1", port), 2) as c:
            c.settimeout(0.02)
            args = fc.oid_bytes(to) + struct.pack("<qQ", 1, 1)
            burst = b"".join(struct.pack("<IBBHIIQ16sQ", 48 + len(args), 1, 0, 0, fc.OP_TRANSFER, 0, 1, fc.oid_bytes(i), 0) +
                             args for i in froms for _ in range(10))
            while not stop.is_set():
                try:
                    c.sendall(burst)
                    while c.recv(1 << 20):
                        pass
                except OSError:
                    pass

    loads = [threading.Thread(target=load, args=a) for a in ((ports[0], mine[0][:3], mine[1][0]),
                                                             (ports[1], mine[1], mine[0][0]))]
    pr.proxies[3].cut()
    for x in loads:
        x.start()
    try:
        fc.wait(lambda: backlog(pr) > 1024, "1,024 follow-ups")
        for p in links or pr.proxies:
            p.cut()
        time.sleep(1.5)
    finally:
        stop.set()
        for x in loads:
            x.join()


def t11():
    pr = th.Pair(proxied=True, extra=("--replica-timeout-ms", "5000"))  # no NOT READY while the backlog grows
    try:
        a, n = pr.cli
        oid, victim = accounts(a)
        at = fc.oid_bytes(oid)
        s, maker = Session(a).id, Session(a).id
        cents = struct.pack("<qQ", 1, 0)
        account = struct.pack("<qQBB6s64s96s", 0, 1, 1, 1, b"", b"e", b"n")
        deposit = lambda port, seq, who=s, **k: sent(port, 1, fc.OP_DEPOSIT, at, cents, who, seq, **k)
        near = lambda port, seq, who=maker, **k: sent(port, 2, fc.ACCOUNT, at, account, who, seq, **k)
        assert deposit(a, 1, timeout=5)[0] == fc.OK
        first = near(a, 1, timeout=5)
        assert first[0] == fc.OK
        cut_with_backlog(pr)

        def refused():
            held = backlog(pr)
            assert held > 1024, held
            got = {"probe": sent(a, 1, 0, bytes(16)),  # net::Client: is this the primary?
                   "read": sent(a, 1, fc.OP_GET_BALANCE, at),
                   "resend": deposit(a, 1), "new deposit": deposit(a, 2),
                   "session not held": deposit(a, 1, b"x" * 16), "unsequenced": sent(a, 1, fc.OP_DEPOSIT, at, cents),
                   "create": sent(a, 2, fc.ACCOUNT, bytes(16), account, maker, 2),
                   "near-create": near(a, 2), "near-create resend": near(a, 1),
                   "near-create, session not held": near(a, 1, b"x" * 16),
                   "delete": sent(a, 3, 0, fc.oid_bytes(victim))}
            wrong = {k: v for k, v in got.items() if v is None or v[0] != fc.E_STALE}
            assert not wrong, wrong
            return held
        held = refused()
        assert pr.wait_promoted(20), pr.nodes[1].text()
        deposit(n, 2), near(n, 2)
        refused()
        kill(pr.nodes[0])
        for p in pr.proxies:
            p.heal()
        pr.rejoin(0)

        def answer(ask):
            end = time.time() + 60
            while (r := ask()) is None or r[0] in (E_OVERLOADED, fc.E_STALE):  # the same sequence, until it is decided
                assert time.time() < end, r
                time.sleep(0.05)
            return r
        assert answer(lambda: deposit(n, 2))[0] == fc.OK
        made = answer(lambda: near(n, 2))
        assert made[0] == fc.OK and made[2] != first[2]
        assert answer(lambda: near(n, 2)) == (fc.OK, True, made[2])
        assert fc.balance(n, oid) == (fc.OK, START + 2)
        assert fc.balance(n, victim) == (fc.OK, START)
        print(f"t11: cut off with {held} follow-ups: only E_STALE; the deposit and the create applied once on the new primary")
    finally:
        pr.stop()


class Raw:
    """One connection that stays open."""
    def __init__(self, port):
        self.c = socket.create_connection(("127.0.0.1", port), 5)
        self.c.settimeout(10)

    def ask(self, kind, op, at, args=b"", s=None, seq=0):
        """The status, or None if the node closed the connection."""
        body = (s + struct.pack("<Q", seq) if s else b"") + args
        try:
            self.c.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(body), kind, 4 if s else 0, 0, op, 0, 1, at, 0) + body)
            h = b""
            while len(h) < 48 or len(h) < struct.unpack_from("<I", h)[0]:
                d = self.c.recv(4096)
                if not d:
                    return None
                h += d
        except ConnectionError:
            return None
        return struct.unpack_from("<H", h, 6)[0]


# AFR-R-62 (docs/AFR_LATE_COPY.md): the first copy of a request arrives after its resend was refused for load. The other
# refusals, and net::Client, are in test_late_copy.
def t12():
    pr = th.Pair(proxied=True, extra=("--standby-reads", "500"))
    try:
        a, n = pr.cli
        oid, _ = accounts(a)
        at, cents, who = fc.oid_bytes(oid), struct.pack("<qQ", 1, 0), Session(a).id
        first = Raw(a)
        assert first.ask(1, fc.OP_GET_BALANCE, at) == fc.OK
        cut_with_backlog(pr, pr.proxies[3:5])
        for shard in (0, 1):
            assert Raw(a + shard).ask(3, 0, bytes(16)) in (fc.E_NOT_FOUND, E_OVERLOADED)
            assert Raw(n + shard).ask(3, 0, bytes(16)) == fc.E_STANDBY
        second = Raw(a)
        assert second.ask(1, fc.OP_DEPOSIT, at, cents, who, 1) == E_OVERLOADED
        for p in pr.proxies[3:5]:
            p.heal()
        # Both: what shard 1 still has to send becomes shard 0's backlog again.
        fc.wait(lambda: backlog(pr, 1) == backlog(pr) == 0, "drained", 60)
        assert first.ask(1, fc.OP_DEPOSIT, at, cents, who, 1) is None
        assert fc.balance(a, oid) == (fc.OK, START)
        assert second.ask(1, fc.OP_DEPOSIT, at, cents, who, 2) == fc.OK
        assert fc.balance(a, oid) == (fc.OK, START + 1)
        print("t12: refused for load, then its late first copy: not run, connection closed; standby shards say E_STANDBY to the probe")
    finally:
        pr.stop()


TESTS = ("s1", "s2", "s5", "s6", "s7", "s8", "t1", "t2", "t3", "t4", "t5", "t6a", "t6b", "t7a", "t7b", "t7c", "t7c_ckpt", "t7d", "t7d_fewer",
         "t8", "t9", "t10", "t11", "t12")

if __name__ == "__main__":
    for name in sys.argv[2:] or TESTS:
        globals()[name]()
    print("test_two_copy: OK")
