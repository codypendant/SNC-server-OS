#!/usr/bin/env python3
"""Promotion guard and rule RJ (docs/AFR_RESTART_YIELD_BUILD_PLAN.md slice S2),
sync pair plus witnesses (test_health.Pair):
g1   on a proven standby: SIGUSR1 without a request does not promote (T9);
     bare PROMOTE, PROMOTE at the node's own term and at term + 2 are
     refused (T10, T11b); PROMOTE FORCE on a node the record does not name
     is refused where it executes (T10); SLOT from an endpoint the witnesses
     do not dial is refused as ambiguous (T11b);
g6   the standby restarts just after the primary dies, before failover_ms:
     no promotion (T6);
g7   a decided promotion left unexecuted (PROMOTE held), then the named
     standby restarted (unproven): no promotion, the witness logs the
     refusal (T7); --rejoin on that node refuses with status 7 (T13); started
     as a standby, PROMOTE FORCE promotes it, logged as possible loss, and it
     serves (T10, T13);
g8   a PROMOTE delivered again (a retry whose first reply was lost):
     exactly one promotion, term 1 (T8);
g11  a new witness with an old-build node (no proof in STATUS, bare PROMOTE
     only): never asked to promote (T11; the other direction, a bare PROMOTE
     to a new node, is in g1);
g16  failover, node 0 rejoins as standby, failover back: node 0 is
     promoted at term 2 (its slot is its endpoint, not its role);
g12  after a failover, the old primary's --rejoin with the new primary down
     refuses with status 6 and never starts as primary (T12);
g14  --rejoin with no witness answering refuses with status 5 (T14);
g15  reverse.py's case: node 0 gone for good, node 1 restarted without its
     newest flush block: no promotion, node 1 stays an unproven standby
     and the acknowledged account is not answered missing (T15, and T5's
     retained READY with only an unproven standby).
Usage: test_promote_guard.py BUILD_DIR [TEST ...]"""
import signal
import shutil
import tempfile
import time

import test_fail_closed as fc
import test_health as th
import test_proven as tp

TIMEOUT0 = tp.TIMEOUT0


def role(port):
    return th.fields(th.ask(port, "STATUS", 2)[0]).get("role")


def exits(args, status, timeout=60):
    p = th.Proc(args)
    try:
        code = p.p.wait(timeout=timeout)
    except Exception:
        p.stop()
        raise AssertionError("did not exit\n" + p.text())
    time.sleep(0.2)
    assert code == status, f"exit {code}, wanted {status}\n" + p.text()
    assert "starting as primary" not in p.text(), p.text()
    return p.text()


def g1():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        assert tp.wait_proven(pr, "1")
        pr.nodes[1].signal(signal.SIGUSR1)
        assert pr.nodes[1].wait_for(r"promote refused: SIGUSR1 without an accepted PROMOTE request", 10), \
            pr.nodes[1].text()
        for line, want in (("PROMOTE", "NO PROMOTE <term>"), (f"PROMOTE 0 {pr.uuid}", "NO term"),
                           (f"PROMOTE 2 {pr.uuid}", "NO term"), ("PROMOTE FORCE 0", "NO term")):
            r = th.ask(pr.adm[1], line)[0]
            assert r.startswith(want), (line, r)
        assert th.ask(pr.adm[1], "PROMOTE FORCE 1")[0] == "OK"
        assert pr.nodes[1].wait_for(r"promote refused: the witnesses do not name this node primary at term 1", 10), \
            pr.nodes[1].text()
        r = th.ask(pr.wit[0], f"SLOT {pr.uuid} 127.0.0.1:1")[0]
        assert r == "NO ambiguous identity", r
        time.sleep(0.5)
        assert role(pr.adm[1]) == "s" and pr.state()[2] == 0, pr.state()
        print("g1: SIGUSR1, bare, own-term, term+2 and unnamed FORCE all refused; unknown endpoint ambiguous")
    finally:
        pr.stop()


def standby_args(pr):
    return [f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1]


def g7():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        oid = fc.create_here(pr.cli[0])
        assert fc.deposit(pr.cli[0], oid, 5) == fc.OK
        want = fc.balance(pr.cli[0], oid)
        assert tp.wait_proven(pr, "1")
        assert th.ask(pr.adm[1], "DEBUG PROMOTE-HOLD 1")[0] == "OK"
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        t_end = time.time() + 30
        while not (pr.state() and pr.state()[1] == 1 and pr.state()[2] == 1):
            assert time.time() < t_end, pr.state()
            time.sleep(0.05)
        assert any(w.wait_for(r"decided promotion refused by node 1 at term 1", 10) for w in pr.w)
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        pr.nodes[1] = th.Proc(standby_args(pr))
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        time.sleep(3)
        assert role(pr.adm[1]) == "s", pr.nodes[1].text()
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        exits([f"{th.BUILD}/snc_server"] + pr.args[1] +
              ["--rejoin", f"{pr.b + 20},127.0.0.1:{pr.adm[0]},127.0.0.1:{pr.b + 70}"], 7)
        pr.nodes[1] = th.Proc(standby_args(pr))
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        assert th.ask(pr.adm[1], "PROMOTE FORCE 1")[0] == "OK"
        assert pr.nodes[1].wait_for(r"PROMOTE FORCE: promoting to term 1 without proof", 10), pr.nodes[1].text()
        assert pr.wait_promoted(30), pr.nodes[1].text()
        got = fc.balance(pr.cli[1], oid)
        assert got == want, (got, want, pr.nodes[1].text()[-1500:])
        print("g7: decided promotion unexecuted and standby restarted: no promotion; --rejoin refused (7); "
              "PROMOTE FORCE promoted it and it serves the acknowledged balance")
    finally:
        pr.stop()


def g6():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        pr.nodes[1].p.wait()
        pr.nodes[1] = th.Proc(standby_args(pr))
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        time.sleep(th.FAILOVER_MS / 1000 + 4)
        assert role(pr.adm[1]) == "s" and "promoted to primary" not in pr.nodes[1].text(), pr.nodes[1].text()
        print("g6: standby restarted inside the failover window: not promoted")
    finally:
        pr.stop()


def g8():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        assert th.ask(pr.adm[1], "DEBUG PROMOTE-HOLD 1")[0] == "OK"
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        t_end = time.time() + 30
        while not (pr.state() and pr.state()[1] == 1 and pr.state()[2] == 1):
            assert time.time() < t_end, pr.state()
            time.sleep(0.05)
        # Every witness has been refused once, so what follows is its retry.
        assert all(w.wait_for(r"decided promotion refused by node 1 at term 1", 10) for w in pr.w)
        assert th.ask(pr.adm[1], "DEBUG PROMOTE-HOLD 0")[0] == "OK"
        assert pr.wait_promoted(30), pr.nodes[1].text()
        replies = [th.ask(pr.adm[1], f"PROMOTE 1 {pr.uuid}")[0] for _ in range(2)]
        assert all(r.startswith("NO") for r in replies), replies
        time.sleep(1)
        f = th.fields(th.ask(pr.adm[1], "STATUS", 2)[0])
        assert f.get("role") == "p" and f.get("term") == "1", f
        assert pr.nodes[1].text().count("promoted to primary") == 1, pr.nodes[1].text()
        print("g8: refused PROMOTE retried by the witness promoted; delivered again: refused, one promotion, term 1")
    finally:
        pr.stop()


def g16():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        assert pr.wait_promoted(30), pr.state()
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        t_end = time.time() + 60
        while th.fields(th.ask(pr.adm[0], "STATUS", 2)[0] or "").get("proven") != "1":
            assert time.time() < t_end, pr.nodes[0].text()
            time.sleep(0.1)
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        t_end = time.time() + 30
        while not (pr.state() and pr.state()[1] == 2 and role(pr.adm[0]) == "p"):
            assert time.time() < t_end, (pr.state(), pr.nodes[0].text()[-2000:])
            time.sleep(0.1)
        print("g16: failover and back: node 0 (slot 0), rejoined as a proven standby, promoted at term 2")
    finally:
        pr.stop()


def g11():
    work = tempfile.mkdtemp(prefix="snc-guard-")
    prim, sb = th.FakeNode("p"), th.FakeNode("s", old=True)
    w = None
    try:
        w, _ = th.fake_witness(work, prim, sb)
        prim.health_ok = prim.status_ok = False
        time.sleep(2)
        assert any(v == "STATUS" for _, v in sb.verbs), sb.verbs
        sent = [v for _, v in sb.verbs if v.startswith("PROMOTE")]
        assert not sent and sb.role == "s", sent[:3]
        print("g11: new witness, old-build standby (no proof): never asked to promote")
    finally:
        if w:
            w.stop()
        shutil.rmtree(work, ignore_errors=True)


def g12():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        assert pr.wait_promoted(30), pr.state()
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        exits([f"{th.BUILD}/snc_server"] + pr.args[0], 6)
        print("g12: --rejoin with the named primary down refused (6)")
    finally:
        pr.stop()


def g14():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        for w in pr.w:
            w.stop()
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        exits([f"{th.BUILD}/snc_server"] + pr.args[0], 5)
        print("g14: --rejoin with no witness majority refused (5)")
    finally:
        pr.stop()


def g15():
    pr = th.Pair(extra=TIMEOUT0)
    try:
        tp.writes(pr)
        oid = fc.create_here(pr.cli[0])
        assert tp.wait_proven(pr, "1")
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        tp.zero_newest(f"{pr.work}/n1")
        pr.nodes[1] = th.Proc(standby_args(pr))
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        time.sleep(th.FAILOVER_MS / 1000 + 4)
        st = pr.state()
        assert st[2] == 0 and st[1] == 0, st
        f = th.fields(th.ask(pr.adm[1], "STATUS", 2)[0])
        assert f.get("role") == "s" and f.get("proven") == "0", f
        try:
            st = fc.balance(pr.cli[1], oid)[0]
        except OSError:
            st = None
        assert st != fc.E_NOT_FOUND, st
        print("g15: primary gone, standby restarted without its newest flush: not promoted, unproven")
    finally:
        pr.stop()


TESTS = {"g1": g1, "g6": g6, "g7": g7, "g8": g8, "g11": g11, "g12": g12, "g14": g14, "g15": g15, "g16": g16}
for name in th.ONLY or TESTS:
    TESTS[name]()
