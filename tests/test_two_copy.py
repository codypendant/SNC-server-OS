#!/usr/bin/env python3
"""STATUS min_copies, achievable, writes_waiting and reduced (docs/AFR_TWO_COPY_BUILD_PLAN.md S2):
s1  witness pair: ha on the primary through steady writes; standby killed: past the timeout this build answers
    alone and says local, reduced; ha once the standby is back;
s2  witness pair at --replica-timeout-ms 0: a write after the standby's death is counted in writes_waiting, and
    achievable=wait, until the standby is back and caught up;
s3  failover: the promoted node runs alone and says so, until the old primary is its proven standby;
s4  a primary with --witness and no --replica-of (no sender): two copies wanted, one achievable;
s5  static pair, timeout 0 (waits) and with --accept-acked-write-loss (one copy is what it asks for);
s6  one node, with and without --data-dir;
s7  link loss: never ha beside live=0.
Usage: test_two_copy.py BUILD_DIR [TEST ...]"""
import shutil
import signal
import struct
import sys
import tempfile
import threading
import time

import test_fail_closed as fc
import test_health as th
from witness_state import authority_id, lease_authority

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


class Deposit(threading.Thread):
    """One deposit of 1 on its own connection, waiting up to 60 s for its answer."""

    def __init__(self, port, oid):
        super().__init__(daemon=True)
        self.port, self.oid, self.status = port, oid, None
        self.start()

    def run(self):
        try:
            self.status = fc.request_once(self.port, 1, fc.OP_DEPOSIT, fc.oid_bytes(self.oid), struct.pack("<qQ", 1, 0), 60)[0]
        except (OSError, RuntimeError):
            pass  # status stays None: no answer


def kill(node):
    node.signal(signal.SIGKILL)
    node.p.wait()


def standby_again(pr):
    pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1])
    assert th.wait_port(pr.adm[1], 30, pr.nodes[1]), pr.nodes[1].text()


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
        kill(pr.nodes[1])
        until(pr.adm[0], ("2", "local", None, "1"), "standby killed")
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        standby_again(pr)
        until(pr.adm[0], ("2", "ha", "0", "0"), "standby back")
        print("s1: witness pair: ha under load, local and reduced alone, ha again")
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
        standby_again(pr)
        end = time.time() + 20
        while th.fields(th.ask(pr.adm[0], "STATUS", 2)[0]).get("live") != "2":
            assert time.time() < end, pr.nodes[0].text()
            time.sleep(0.02)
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


def s3():
    pr = th.Pair()
    try:
        kill(pr.nodes[0])
        assert pr.wait_promoted(20), pr.nodes[1].text()
        until(pr.adm[1], ("2", "local", None, "1"), "promoted, alone")
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        until(pr.adm[1], ("2", "ha", "0", "0"), "old primary back as the standby", 60)
        until(pr.adm[0], ("2", "wait", "0", "0"), "old primary proven", 60)
        print("s3: promoted node local and reduced alone, ha once the old primary is its standby")
    finally:
        pr.stop()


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


def s4():
    c = Static()
    try:
        c.node(0, source="--witness")
        until(c.b + 40, ("2", "local", "0", "1"), "--witness and no --replica-of")
        print("s4: --witness without --replica-of: min_copies=2 achievable=local reduced=1")
    finally:
        c.stop()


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
            f = {}
            while f.get("live") != "0":
                f = th.fields(th.ask(pr.adm[0], "STATUS", 2)[0])
            assert (f["achievable"], f["reduced"]) == ("wait", "1"), f
            for p in pr.proxies[3:5]:
                p.heal()
        print("s7: link lost 20 times: the first STATUS with live=0 says wait, reduced")
    finally:
        pr.stop()


if __name__ == "__main__":
    for name in sys.argv[2:] or ("s1", "s2", "s3", "s4", "s5", "s6", "s7"):
        globals()[name]()
    print("test_two_copy: OK")
