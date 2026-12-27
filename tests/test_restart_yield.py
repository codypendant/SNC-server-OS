#!/usr/bin/env python3
"""Y1, a primary restarting under witnesses probes its standby first
(docs/AFR_RESTART_YIELD_BUILD_PLAN.md slice S3), sync pair plus witnesses
(test_health.Pair, failover 5 s so node 0 is back inside it):
y16  case3: node 0 lost its newest flush (acknowledged deposit 8) and
     restarts: the standby is ahead, node 0 yields (exit 9), the standby is
     promoted and answers deposit 8 (T16); --resume-single-copy does not
     override an ahead standby (T27b);
y19  the standby stopped: every restart exits 11 and never serves, also
     past failover_ms (T19);
y20  no witness majority: exit 5 (T20);
y21  the joint case, node 1 restarted (unproven) and node 0 lost its newest
     flush: node 0 yields, nobody is promoted, nobody serves (T21);
yread on an idle pair (no records), the first superblock read fails, or
     finds none while the start then finds one: exit 1, no sender, no
     service (Codex #696);
y17  a conflict: node 0 served alone with --resume-single-copy (positive
     control, possible loss logged) on a different deposit 8, then restarts
     with the standby back: the hold's write fails first (exit 1, NOT READY
     not sent, T22); a crash once the hold is durable records nothing and
     the next start refuses (T17); then ha-hold is written, NOT READY recorded, exit 10
     (T17); every later start refuses with 8, --rejoin too, the directory
     intact (T18, T13b); --resume-single-copy refused at a term other than
     the record's and for a malformed term (T27b);
yn1  a standby started with an endpoint the witnesses do not dial: exit 5
     (Duet #692 N-1);
y28  both nodes restarted with the record READY: the standby's tail is known
     from its replay and matches, so node 0 starts, records NOT READY before
     its links open and is READY again; an empty shard counts as behind
     (T28: known tail and empty shard); y28c the same after checkpoints
     cover both tails (their crc read from the WAL, not replayed);
y688 the pair re-added under a group its witnesses never used (#688): with
     node 1 still down node 0 does not serve (11); then it starts NOT READY, reaches READY, fails over, and the restarted old
     primary yields to the new one by --rejoin.
Usage: test_restart_yield.py BUILD_DIR [TEST ...]"""
import os
import signal
import struct
import time

import test_fail_closed as fc
import test_health as th
import test_proven as tp

th.FAILOVER_MS = 5000
TIMEOUT0 = tp.TIMEOUT0


def start0(pr, extra=(), env=None):
    old = dict(os.environ)
    os.environ.update(env or {})
    try:
        return th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0] + list(extra))
    finally:
        os.environ.clear()
        os.environ.update(old)


def exits(pr, status, extra=(), env=None, timeout=60):
    p = start0(pr, extra, env)
    try:
        code = p.p.wait(timeout=timeout)
    except Exception:
        p.stop()
        raise AssertionError("did not exit\n" + p.text())
    time.sleep(0.2)
    assert code == status, f"exit {code}, wanted {status}\n" + p.text()
    assert not th.ask(pr.cli[0], "PING", 0.5)[0], p.text()
    return p.text()


def kill(p):
    p.signal(signal.SIGKILL)
    p.p.wait()


def case3(pr):
    """8 acknowledged deposits; node 0 killed and its newest flush zeroed.
    Returns (oid, balance)."""
    oid = fc.create_here(pr.cli[0])
    for _ in range(8):
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
    want = fc.balance(pr.cli[0], oid)
    assert tp.wait_proven(pr, "1")
    kill(pr.nodes[0])
    tp.zero_newest(f"{pr.work}/n0")
    return oid, want


def y16():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        oid, want = case3(pr)
        out = exits(pr, 9)
        assert "standby ahead on shard" in out, out
        assert "(--resume-single-copy refused)" in exits(pr, 9, ("--resume-single-copy", "0"))
        assert pr.wait_promoted(30), pr.nodes[1].text()
        got = fc.balance(pr.cli[1], oid)
        assert got == want, (got, want)
        print("y16: case3 yields (9), also with --resume-single-copy; the standby is promoted with acknowledged "
              "deposit 8")
    finally:
        pr.stop()


def y19():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        pr.nodes[1].signal(signal.SIGSTOP)
        kill(pr.nodes[0])
        t0 = time.time()
        n = 0
        while time.time() - t0 < th.FAILOVER_MS / 1000 * 2:
            assert "did not answer" in exits(pr, 11)
            n += 1
        st = pr.state()
        assert st[1] == 0 and st[2] == 0, st
        print(f"y19: standby stopped: {n} restarts over {time.time() - t0:.1f} s, each exit 11, none served")
    finally:
        pr.stop()


def y20():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        kill(pr.nodes[0])
        for w in pr.w[1:]:
            kill(w)
        assert "not starting" in exits(pr, 5)
        print("y20: one witness of three: exit 5")
    finally:
        pr.stop()


def y21():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        # Node 0 down first, so nothing proves node 1 again after its restart.
        kill(pr.nodes[0])
        kill(pr.nodes[1])
        pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1])
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        tp.zero_newest(f"{pr.work}/n0")
        exits(pr, 9)
        time.sleep(th.FAILOVER_MS / 1000 + 3)
        exits(pr, 9)
        st = pr.state()
        f = th.fields(th.ask(pr.adm[1], "STATUS", 2)[0])
        assert st[1] == 0 and st[2] == 0, st
        assert f.get("role") == "s" and f.get("proven") == "0", f
        print("y21: node 1 restarted and node 0 lost its newest flush: node 0 yields, node 1 not promoted")
    finally:
        pr.stop()


def y17():
    pr = th.Pair()
    try:
        oid, _ = case3(pr)
        pr.nodes[1].signal(signal.SIGSTOP)
        exits(pr, 2, ("--resume-single-copy", "1"))
        for bad in ("abc", "1x", "", "-1"):
            assert "takes a term" in exits(pr, 2, ("--resume-single-copy", bad)), bad
        pr.nodes[0] = start0(pr, ("--resume-single-copy", "0"))
        assert pr.nodes[0].wait_for(r"acknowledged writes may be lost \(G-35\)", 30), pr.nodes[0].text()
        assert th.wait_port(pr.cli[0], 60, pr.nodes[0]), pr.nodes[0].text()
        assert pr.nodes[0].wait_for(r"witness: NOT READY recorded", 30), pr.nodes[0].text()
        for _ in range(3):
            try:
                st = fc.request_once(pr.cli[0], 1, fc.OP_DEPOSIT, fc.oid_bytes(oid), struct.pack("<qQ", 100, 1), 1)[0]
            except TimeoutError:
                st = None
            assert st is None, st  # logged here, not acknowledged
        kill(pr.nodes[0])
        pr.nodes[1].signal(signal.SIGCONT)
        v0 = pr.state()[0]
        out = exits(pr, 1, env={"SNC_DEBUG_HOLD_WRITE_FAIL": "1"})
        assert "could not be written durably" in out, out
        assert pr.state()[0] == v0 and not os.path.exists(f"{pr.work}/n0/ha-hold"), pr.state()
        # A crash once the hold is durable, before NOT READY: nothing
        # recorded, and the hold refuses the next start (T17).
        exits(pr, 99, env={"SNC_DEBUG_HOLD_CRASH": "1"})
        assert pr.state()[0] == v0 and os.path.exists(f"{pr.work}/n0/ha-hold"), pr.state()
        exits(pr, 8)
        os.remove(f"{pr.work}/n0/ha-hold")
        out = exits(pr, 10)
        assert "differs from the standby's" in out and "NOT READY: OK v=" in out, out
        assert os.path.exists(f"{pr.work}/n0/ha-hold")
        st = pr.state()
        assert st[0] > v0 and st[1] == 0 and st[2] == 0 and st[3], st
        exits(pr, 8)
        exits(pr, 8, ("--resume-single-copy", "0"))
        assert "--rejoin" in pr.args[0]
        assert os.path.isdir(f"{pr.work}/n0") and not [x for x in os.listdir(pr.work) if "stale" in x]
        time.sleep(th.FAILOVER_MS / 1000 + 2)
        st2 = pr.state()
        assert st2[1] == 0 and st2[2] == 0, st2
        print("y17: resume served alone (G-35 logged); hold write error exit 1 without NOT READY; conflict held "
              "(10), NOT READY recorded; later starts and --rejoin refused (8), directory intact; "
              "resume at another term refused (2)")
    finally:
        pr.stop()


def yn1():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        kill(pr.nodes[1])
        a = [f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1] + ["--admin-endpoint", "127.0.0.1:1"]
        p = th.Proc(a)
        assert p.p.wait(timeout=60) == 5, p.text()
        assert "ambiguous" in p.text(), p.text()
        print("yn1: a standby whose endpoint the witnesses do not dial refuses to start (5)")
    finally:
        pr.stop()


def yread():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        kill(pr.nodes[1])
        kill(pr.nodes[0])
        i = pr.args[0].index("--rejoin")
        args = pr.args[0][:i] + pr.args[0][i + 2:]
        for how, says in (("fail", "cannot read the superblock"), ("none", "a superblock appeared after the restart checks")):
            os.environ["SNC_DEBUG_SB_FIRST_READ"] = how
            try:
                p = th.Proc([f"{th.BUILD}/snc_server"] + args)
            finally:
                del os.environ["SNC_DEBUG_SB_FIRST_READ"]
            assert p.p.wait(timeout=60) == 1 and says in p.text(), p.text()
            assert "replicating to" not in p.text() and not th.ask(pr.cli[0], "PING", 0.5)[0], p.text()
        print("yread: on an idle pair, a failed or empty first superblock read refuses the start (no sender, no "
              "service); a fresh directory starts (every Pair)")
    finally:
        pr.stop()


def y28(ckpt=False):
    pr = th.Pair(extra=TIMEOUT0 + (("--checkpoint-s", "1") if ckpt else ()))
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        if ckpt:
            time.sleep(3)
        v0 = pr.state()[0]
        kill(pr.nodes[1])
        kill(pr.nodes[0])
        pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1])
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        pr.nodes[0] = start0(pr)
        line = pr.nodes[0].wait_for(r"recorded NOT READY \(this primary started\) at v=", 30)
        assert line, pr.nodes[0].text()
        assert int(line.rsplit("=", 1)[1]) > v0, line
        assert pr.nodes[0].wait_for(r"replicating to", 30), pr.nodes[0].text()
        lines = pr.nodes[0].lines
        assert lines.index(line) < min(i for i, x in enumerate(lines) if "replicating to" in x), pr.nodes[0].text()
        st = pr.wait_ready(30)
        assert st and st[1] == 0 and st[2] == 0, (pr.state(), pr.nodes[0].text())
        assert tp.wait_proven(pr, "1")
        print(f"y28{'c' if ckpt else ''}: both restarted, the standby's tail matches"
              f"{' (covered by a checkpoint)' if ckpt else ''}: NOT READY before links, READY again")
    finally:
        pr.stop()


def y688():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        oid = fc.create_here(pr.cli[0])
        assert fc.deposit(pr.cli[0], oid, 3) == fc.OK
        want = fc.balance(pr.cli[0], oid)
        for p in pr.nodes + pr.w:
            kill(p)
        g = f"7=127.0.0.1:{pr.to0_adm},127.0.0.1:{pr.adm[1]}"
        for i, w in enumerate(pr.w):
            a = list(w.args)
            k = a.index("--primary")
            del a[k:k + 4]
            k = a.index("--new-state")
            del a[k:k + 2]
            pr.w[i] = th.Proc(a + ["--group", g])
        for p in pr.wit:
            assert th.wait_port(p, 30)
        # Node 1 still down: the fresh group knows nothing of its copy, so
        # node 0 does not serve (Duet #696 F-1).
        assert "did not answer" in exits(pr, 11)
        assert "no record naming this node primary" in exits(pr, 2, ["--resume-single-copy", "0"])
        pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1])
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        pr.nodes[0] = start0(pr)
        assert th.wait_port(pr.adm[0], 60, pr.nodes[0]), pr.nodes[0].text()

        def rec():
            best = None
            for p in pr.wit:
                r = th.ask(p, "READ ha/7", 1.0)[0]
                v = (r or "").split()
                if len(v) >= 6 and v[0] == "STATE":
                    c = (int(v[1]), int(v[3]), int(v[5]), v[4] == "1")
                    best = c if best is None or c[0] > best[0] else best
            return best

        t_end = time.time() + 30
        while not (rec() and not rec()[3]):
            assert time.time() < t_end, (rec(), pr.nodes[0].text())
            time.sleep(0.1)
        kill(pr.nodes[0])
        t_end = time.time() + 30
        while not (rec() and rec()[2] == 1):
            assert time.time() < t_end, (rec(), pr.nodes[1].text())
            time.sleep(0.1)
        assert pr.nodes[1].wait_for(r"promot", 10), pr.nodes[1].text()
        got = fc.balance(pr.cli[1], oid)
        assert got == want, (got, want)
        pr.nodes[0] = start0(pr)
        assert pr.nodes[0].wait_for(r"rejoin: .*standby", 60), pr.nodes[0].text()
        print("y688: re-added under fresh group 7: no service with node 1 down (11, override 2); then READY, failover, "
              "old primary rejoins as standby")
    finally:
        pr.stop()


TESTS = {"y16": y16, "y19": y19, "y20": y20, "y21": y21, "y17": y17, "yn1": yn1, "yread": yread, "y28": y28, "y28c": lambda: y28(True), "y688": y688}
for name in th.ONLY or TESTS:
    TESTS[name]()
