#!/usr/bin/env python3
"""A failed node that returns as a standby at an older term takes on its primary's and can take over
again (AFR-R-60, docs/AFR_STANDBY_TERM.md). test_health.Pair: a sync pair and three witnesses, ten
acknowledged deposits, a failover, the failed node returns, then the primary is killed:
plain       node 0 returns on its own directory with --standby
quick       it returns before the witnesses promote node 1
usual       the pair fails over twice; node 1 returns with its first command line, which has --standby
cleared     node 0 returns cleared, with --space-uuid and no --seed-from
            Each time the standby is proven at the primary's term, is promoted and has every balance.
checkpoint  as plain, a checkpoint on node 0 held while the link forms: the group stays NOT READY and
            nothing is promoted until the checkpoint ends, then as plain
restart     node 1 is down when node 0 returns, and probes it when it starts: it serves, then as plain
held        as restart, each node with a write the other lacks: node 1 holds (exit 10), and node 0, now
            at node 1's term, is not promoted
no_witness  no --witness (--accept-acked-write-loss): node 1 is stopped (SIGSTOP), node 0 promoted by
            hand, node 1 continues: it is fenced, and only node 0 acknowledges
Usage: test_standby_term_pair.py BUILD_DIR [TEST ...]"""
import shutil
import signal
import threading
import time

import test_fail_closed as fc
import test_health as th


def kill(node):
    node.signal(signal.SIGKILL)
    node.p.wait()


def status(pr, i):
    f = th.fields(th.ask(pr.adm[i], "STATUS", 3)[0])
    return {k: f.get(k) for k in ("role", "term", "live", "proven")}


def until(what, ok, timeout=30):
    t_end = time.time() + timeout
    while not ok():
        assert time.time() < t_end, what
        time.sleep(0.05)


def standby(pr, i, *extra):
    """Node i as a plain standby on the port its peer dials."""
    a = pr.args[i][:]
    if "--rejoin" in a:
        at = a.index("--rejoin")
        del a[at:at + 2]
    port = pr.b + (60 if i == 0 else 20)
    pr.nodes[i] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(port)] + a + list(extra))
    assert th.wait_port(pr.adm[i], 30, pr.nodes[i]), pr.nodes[i].text()


def promoted(pr, i, term):
    until(f"node {i} promoted to term {term}",
          lambda: status(pr, i)["role"] in ("p", "n") and pr.state()[1:3] == (term, i))


def failover_to(pr, i, term):
    kill(pr.nodes[1 - i])
    promoted(pr, i, term)


def start(pr, i):
    pr.nodes[i] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[i])


def pair(case):
    pr = th.Pair()
    try:
        ids = [fc.create_here(pr.cli[0]) for _ in range(10)]
        for oid in ids:
            assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        want = [fc.balance(pr.cli[0], oid) for oid in ids]
        back, term = 0, 1
        if case == "quick":
            for w in pr.w:
                w.signal(signal.SIGSTOP)
            kill(pr.nodes[0])
            standby(pr, 0)
            for w in pr.w:
                w.signal(signal.SIGCONT)
            promoted(pr, 1, 1)
        elif case == "held":
            assert th.ask(pr.adm[0], "DEBUG REPL-PAUSE 1", 3)[0] == "OK"
            t = threading.Thread(target=unanswered, args=(pr.cli[0], ids[0], 1))
            t.start()
            until("node 0 holds an unanswered write", lambda: waiting(pr, 0))
            failover_to(pr, 1, 1)
            t.join()
        else:
            failover_to(pr, 1, 1)
        if case == "usual":
            start(pr, 0)
            assert pr.wait_ready(30, 1), pr.nodes[0].text()
            until("node 0 proven", lambda: status(pr, 0)["proven"] == "1")
            failover_to(pr, 0, 2)
            back, term = 1, 2
            standby(pr, 1)
        elif case == "cleared":
            shutil.rmtree(f"{pr.work}/n0")
            standby(pr, 0, "--space-uuid", pr.uuid)
        elif case == "checkpoint":
            pr.nodes[1].signal(signal.SIGSTOP)
            standby(pr, 0, "--checkpoint-s", "1")
            hold(pr, "commit 1")
            until("the checkpoint is held", lambda: hold(pr, "?") == "OK at_commit=1")
            pr.nodes[1].signal(signal.SIGCONT)
            for _ in range(20):
                time.sleep(0.1)
                assert status(pr, 0)["term"] == "0" and status(pr, 1)["live"] == "0"
                assert pr.state()[1:3] == (1, 1)
            assert not pr.wait_ready(0.1, 1)
            hold(pr, "commit 0")
            t0 = time.time()
            assert pr.wait_ready(30, 1), pr.nodes[0].text()
            print(f"   READY {time.time() - t0:.1f} s after the checkpoint ended")
        elif case in ("restart", "held"):
            if case == "held":
                t = threading.Thread(target=unanswered, args=(pr.cli[1], ids[1], 1))
                t.start()
                until("node 1 holds an unanswered write", lambda: waiting(pr, 1))
            kill(pr.nodes[1])
            if case == "held":
                t.join()
            standby(pr, 0)
            start(pr, 1)
            if case == "held":
                assert pr.nodes[1].p.wait(30) == 10, pr.nodes[1].text()
                assert status(pr, 0) == {"role": "s", "term": "1", "live": "0", "proven": "0"}, status(pr, 0)
                time.sleep(3 * th.FAILOVER_MS / 1000)
                assert status(pr, 0)["role"] == "s" and pr.state()[1:3] == (1, 1)
                return "held: node 1 exits 10, node 0 is not promoted"
        elif case == "plain":
            standby(pr, 0)
        assert pr.wait_ready(30, term), pr.nodes[1 - back].text()
        until(f"node {back} proven at term {term}",
              lambda: (status(pr, back)["term"], status(pr, back)["proven"]) == (str(term), "1"))
        assert fc.deposit(pr.cli[1 - back], ids[0], 1) == fc.OK
        want[0] = fc.balance(pr.cli[1 - back], ids[0])
        failover_to(pr, back, term + 1)
        until("reads", lambda: fc.request_once(pr.cli[back], 1, fc.OP_GET_BALANCE, fc.oid_bytes(ids[0]), b"", 2)[0] == 0)
        assert [fc.balance(pr.cli[back], oid) for oid in ids] == want
        return f"{case}: node {back} is proven at term {term}, promoted to {term + 1}, every balance right"
    finally:
        pr.nodes[1].signal(signal.SIGCONT)
        pr.stop()


def hold(pr, what):
    r = th.ask(pr.adm[0], f"DEBUG CKPT-HOLD {what}", 3)[0]
    assert r.startswith("OK"), r
    return r


def unanswered(*args):
    try:
        assert fc.deposit(*args) != fc.OK
    except (RuntimeError, OSError):
        pass  # its node was killed


def waiting(pr, i):
    """For the other node: on node i's disk it is, so that a kill leaves it there."""
    g = th.fields(th.ask(pr.adm[i], "GAUGES", 3)[0])
    return any(g[f"s{s}.waiters_now"] != "0" and g[f"s{s}.wal_undurable"] == "0" for s in (0, 1))


def no_witness():
    pr = th.Pair()
    try:
        for n in pr.nodes:
            kill(n)
        for i, a in enumerate(pr.args):
            shutil.rmtree(f"{pr.work}/n{i}")  # a new space: the witnesses only hand out its lease blocks
            a[a.index("--witness")] = "--leases"
            a.append("--accept-acked-write-loss")
        first = pr.args[0][:]
        del first[first.index("--rejoin"):first.index("--rejoin") + 2]
        pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + first)
        assert th.wait_port(pr.adm[0], 30, pr.nodes[0]), pr.nodes[0].text()
        standby(pr, 1, "--space-uuid", th.fields(th.ask(pr.adm[0], "HEALTH", 3)[0])["uuid"])
        until("live", lambda: status(pr, 0)["live"] == "2")
        oid = fc.create_here(pr.cli[0])
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        kill(pr.nodes[0])
        assert th.ask(pr.adm[1], "PROMOTE FORCE 1", 3)[0] == "NO unknown request"
        assert th.ask(pr.adm[1], "PROMOTE", 3)[0] == "OK"
        until("node 1 promoted", lambda: status(pr, 1)["role"] == "p")
        standby(pr, 0)
        until("node 0 at term 1", lambda: status(pr, 1)["live"] == "2" and status(pr, 0)["term"] == "1")
        pr.nodes[1].signal(signal.SIGSTOP)
        assert th.ask(pr.adm[0], "PROMOTE", 3)[0] == "OK"
        until("node 0 promoted", lambda: status(pr, 0)["role"] == "p")
        assert status(pr, 0)["term"] == "2"
        pr.nodes[1].signal(signal.SIGCONT)
        until("node 1 fenced", lambda: status(pr, 1)["role"] == "f")
        assert fc.deposit(pr.cli[1], oid, 1) != fc.OK
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        return "no_witness: node 0 serves at term 2, node 1 is fenced"
    finally:
        pr.nodes[1].signal(signal.SIGCONT)
        pr.stop()


TESTS = ("plain", "quick", "usual", "cleared", "checkpoint", "restart", "held", "no_witness")
if __name__ == "__main__":
    for name in th.ONLY or TESTS:
        print(no_witness() if name == "no_witness" else pair(name), flush=True)
