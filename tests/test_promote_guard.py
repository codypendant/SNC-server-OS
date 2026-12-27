#!/usr/bin/env python3
"""Promotion guard and rule RJ (docs/AFR_RESTART_YIELD_BUILD_PLAN.md slice S2),
sync pair plus witnesses (test_health.Pair):
g1   on a proven standby: SIGUSR1 without a request does not promote (T9);
     bare PROMOTE, PROMOTE at the node's own term and at term + 2 are
     refused (T10, T11b); PROMOTE FORCE on a node the record does not name
     is refused where it executes (T10); SLOT from an endpoint the witnesses
     do not dial is refused as ambiguous (T11b);
g6   the standby restarts after a witness took its STATUS (proven) and
     before the decision (witness DEBUG PROMOTE-GATE): decided, refused,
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
g17  --rejoin under a learned record: self-named at its own nonzero term
     starts as primary; a peer claiming primary against a self-named record,
     or at another term than a peer-named record, is refused with the
     directory intact;
g18  witnesses configured (A, B) and (A, C): --rejoin refused (5);
g19  --host 0.0.0.0 with --witness and no --admin-endpoint refused (2);
g12  after a failover, the old primary's --rejoin with the new primary down
     refuses with status 6 and never starts as primary (T12);
g14  --rejoin with no witness answering refuses with status 5 (T14);
g15  reverse.py's case: node 0 gone for good, node 1 restarted without its
     newest flush block: no promotion, node 1 stays an unproven standby
     and the acknowledged account is not answered missing (T15, and T5's
     retained READY with only an unproven standby).
Usage: test_promote_guard.py BUILD_DIR [TEST ...]"""
import glob
import os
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
    pr = th.Pair(extra=TIMEOUT0, witness_extra=("--debug", "1"))
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        assert all(th.ask(w, "DEBUG PROMOTE-GATE 1")[0] == "OK" for w in pr.wit)
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        # A witness took node 1's STATUS (proven) and has not proposed yet.
        assert any(w.wait_for(r"promotion gated after the standby's STATUS", 15) for w in pr.w)
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        pr.nodes[1] = th.Proc(standby_args(pr))
        assert th.wait_port(pr.adm[1], 60, pr.nodes[1]), pr.nodes[1].text()
        assert all(th.ask(w, "DEBUG PROMOTE-GATE 0")[0] == "OK" for w in pr.wit)
        t_end = time.time() + 15
        while not (pr.state()[1] == 1 and pr.state()[2] == 1):
            assert time.time() < t_end, pr.state()
            time.sleep(0.05)
        assert any(w.wait_for(r"decided promotion refused by node 1 at term 1", 10) for w in pr.w)
        time.sleep(2)
        assert role(pr.adm[1]) == "s" and "promoted to primary" not in pr.nodes[1].text(), pr.nodes[1].text()
        print("g6: standby restarted between the witness's STATUS sample and its decision: decided, refused, "
              "not promoted")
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
        assert pr.wait_ready(60, term=1), pr.state()  # promotable (Duet #692 F-2)
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        t_end = time.time() + 30
        while not (pr.state() and pr.state()[1] == 2 and role(pr.adm[0]) == "p"):
            assert time.time() < t_end, (pr.state(), pr.nodes[0].text()[-2000:])
            time.sleep(0.1)
        print("g16: failover and back: node 0 (slot 0), rejoined as a proven standby, promoted at term 2")
    finally:
        pr.stop()


def rejoin_args(pr, k, peer_adm):
    """Node k's command line with --rejoin naming peer_adm as the other node's admin port."""
    a = [f"{th.BUILD}/snc_server"] + [x for x in pr.args[k]]
    if "--rejoin" in a:
        i = a.index("--rejoin")
        del a[i:i + 2]
    standby_port = pr.b + 60 if k == 0 else pr.b + 20
    return a + ["--rejoin", f"{standby_port},127.0.0.1:{peer_adm},127.0.0.1:{pr.b + 99}"]


def intact(pr, k):
    return os.path.isdir(f"{pr.work}/n{k}") and not glob.glob(f"{pr.work}/n{k}.stale-*")


def g17():
    """RJ, a learned record against what the peer says (Codex #692 item 1,
    item 2 without a map)."""
    pr = th.Pair(extra=TIMEOUT0)
    fake = None
    try:
        tp.writes(pr)
        assert tp.wait_proven(pr, "1")
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        assert pr.wait_promoted(30), pr.state()
        # Node 0 rejoins the primary the record names, with
        # --resume-single-copy: refused before its directory moves (S3).
        out = exits(rejoin_args(pr, 0, pr.adm[1]) + ["--resume-single-copy", "0"], 2)
        assert "refused before anything moves" in out and intact(pr, 0), out
        # The record names node 1 at term 1. Node 1 restarts with --rejoin:
        # its directory is at term 1 too, node 0 is down: it starts as
        # primary, and with its standby unanswered never serves (S3, Y1).
        pr.nodes[1].signal(signal.SIGKILL)
        pr.nodes[1].p.wait()
        pr.nodes[1] = th.Proc(rejoin_args(pr, 1, pr.adm[0]))
        assert pr.nodes[1].p.wait(timeout=60) == 11, pr.nodes[1].text()
        assert "starting as primary" in pr.nodes[1].text(), pr.nodes[1].text()
        # The record names node 1; a peer that says it is primary of the
        # space (an old primary at term 0): refused, directory intact.
        fake = th.FakeNode("p", uuid=pr.uuid, term=0)
        out = exits(rejoin_args(pr, 1, fake.port), 6)
        assert "name this node primary at term 1" in out and intact(pr, 1), out
        # The record names node 1, node 0 rejoins: a peer saying primary at
        # the wrong term (0) is not the one named: refused, directory intact.
        out = exits(rejoin_args(pr, 0, fake.port), 6)
        assert "name the other node primary at term 1" in out and intact(pr, 0), out
        print("g17: rejoin with --resume-single-copy refused, directory intact; self-named at its own term 1 starts "
              "as primary (and, its standby down, exits 11); a conflicting peer (self-named) or a peer at "
              "the wrong term (peer-named) refused with the directory intact")
    finally:
        if fake:
            fake.sock.close()
        pr.stop()


def g18():
    """Two witnesses configure the pair (A, B), one (A, C): node A's slot is
    the same everywhere, the group is not (Codex #692 item 3)."""
    pr = th.Pair(extra=TIMEOUT0)
    try:
        w = pr.w[2]
        args = list(w.p.args)
        w.stop()
        i = args.index("--standby")
        args[i + 1] = "127.0.0.1:1"
        if "--new-state" in args:
            j = args.index("--new-state")
            del args[j:j + 2]
        pr.w[2] = th.Proc(args)
        assert th.wait_port(pr.wit[2], 15, pr.w[2]), pr.w[2].text()
        pr.nodes[0].signal(signal.SIGKILL)
        pr.nodes[0].p.wait()
        out = exits([f"{th.BUILD}/snc_server"] + pr.args[0], 5)
        assert "disagree on this group's node endpoints" in out, out
        print("g18: witnesses configured (A, B) and (A, C): node A's --rejoin refused (5)")
    finally:
        pr.stop()


def g19():
    """--host 0.0.0.0 under witnesses: the default admin endpoint would name
    no address a witness dials (Duet #692 F-1)."""
    work = tempfile.mkdtemp(prefix="snc-guard-")
    try:
        out = exits([f"{th.BUILD}/snc_server", "--host", "0.0.0.0", "--data-dir", f"{work}/n", "--admin-port", "1",
                     "--witness", "127.0.0.1:1", "--replica-of", "127.0.0.1:1", "--lease-authority",
                     "0123456789abcdef"], 2, 20)
        assert "needs --admin-endpoint" in out, out
        print("g19: --host 0.0.0.0 with --witness and no --admin-endpoint refused (2)")
    finally:
        shutil.rmtree(work, ignore_errors=True)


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


TESTS = {"g1": g1, "g6": g6, "g7": g7, "g8": g8, "g11": g11, "g12": g12, "g14": g14, "g15": g15, "g16": g16, "g17": g17, "g18": g18, "g19": g19}
for name in th.ONLY or TESTS:
    TESTS[name]()
