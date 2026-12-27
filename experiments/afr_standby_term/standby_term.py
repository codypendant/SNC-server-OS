#!/usr/bin/env python3
"""A standby whose directory is at an older term than its primary (docs/AFR_STANDBY_TERM.md).
tests/test_health.Pair: a sync pair, three witnesses, 10 acknowledged deposits, one failover (or
two), then the failed node returns as a standby in one of these ways, and the primary dies:

plain       node 0 on its own directory with --standby
quick       node 0 returns with --standby at once, before the witnesses promote node 1
usual       the pair fails over twice; node 1 returns with its usual command line, which has --standby
cleared     node 0 cleared, --standby --space-uuid, no --seed-from
seeded      control: node 0 cleared, --standby --seed-from
rejoin      control: node 0 with its usual command line, which has --rejoin
workaround  as plain, but before the primary dies the standby is stopped, cleared and seeded
no_witness  no --witness (--accept-acked-write-loss): node 0 returns as in plain, node 1 is stopped
            (SIGSTOP), node 0 is promoted by hand, node 1 continues; do both acknowledge a deposit?
no_witness_seeded  control: the same with node 0 seeded
term_only   as plain, after the stored term, and nothing else, was set to the primary's
relaxed     as plain, the standby taking a proof of a newer term as its own
relaxed_2   as relaxed, the witnesses also proposing a standby of an older term

The last three need a build with diag.patch and do not run by default. Each case prints both STATUS
answers once the witnesses hold READY, and who serves 10 s after the primary was killed (--failover-ms
is 1 s). If nobody does, the primary is started again and its balances are checked.
Usage: PYTHONPATH=<checkout>/tests standby_term.py BUILD_DIR [CASE ...]"""
import os
import shutil
import signal
import subprocess
import sys
import time

import test_fail_closed as fc
import test_health as th


def kill(node):
    node.signal(signal.SIGKILL)
    node.p.wait()


def status(pr, i):
    f = th.fields(th.ask(pr.adm[i], "STATUS", 3)[0])
    return {k: f.get(k) for k in ("role", "term", "live", "proven", "achievable")}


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


def failover_to(pr, i, term):
    kill(pr.nodes[1 - i])
    until(f"node {i} promoted", lambda: status(pr, i)["role"] in ("p", "n") and pr.state()[1:3] == (term, i))


def run(case):
    if case.startswith("relaxed"):
        os.environ["DIAG_RELAXED"] = "1"
    if case == "relaxed_2":
        os.environ["DIAG_RELAXED_WITNESS"] = "1"
    pr = th.Pair()
    try:
        ids = [fc.create_here(pr.cli[0]) for _ in range(10)]
        for oid in ids:
            assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        want = [fc.balance(pr.cli[0], oid) for oid in ids]
        if case == "quick":
            kill(pr.nodes[0])
            standby(pr, 0)
            print(f"   node 0 is back as a standby; witnesses (version, term, node, degraded) = {pr.state()}")
            until("node 1 promoted", lambda: pr.state()[1:3] == (1, 1))
        else:
            failover_to(pr, 1, 1)
        back, term = 0, 1
        if case == "usual":
            pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
            assert pr.wait_ready(30, 1), pr.nodes[0].text()
            until("node 0 proven", lambda: status(pr, 0)["proven"] == "1")
            failover_to(pr, 0, 2)
            back, term = 1, 2
            standby(pr, 1)
        elif case == "rejoin":
            pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
        elif case == "quick":
            pass
        elif case in ("cleared", "seeded"):
            shutil.rmtree(f"{pr.work}/n0")
            standby(pr, 0, *(("--seed-from", f"pair-1@127.0.0.1:{pr.b + 80}") if case == "seeded" else
                             ("--space-uuid", pr.uuid)))
        else:
            if case == "term_only":
                subprocess.run([f"{th.BUILD}/diag_set_term", f"{pr.work}/n0", "1"], check=True, stdout=subprocess.DEVNULL)
            standby(pr, 0)
        ready = pr.wait_ready(30, term)
        assert ready, pr.nodes[1 - back].text()
        if case == "workaround":
            kill(pr.nodes[0])
            shutil.rmtree(f"{pr.work}/n0")
            standby(pr, 0, "--seed-from", f"pair-1@127.0.0.1:{pr.b + 80}")
            until("proven", lambda: status(pr, 0)["proven"] == "1")
            assert pr.wait_ready(30, term)
        time.sleep(3)  # a dozen pings on the live link
        print(f"{case}: witnesses READY at term {term}; primary {status(pr, 1 - back)}; standby {status(pr, back)}")
        assert fc.deposit(pr.cli[1 - back], ids[0], 1) == fc.OK  # acknowledged on both copies
        want[0] = fc.balance(pr.cli[1 - back], ids[0])
        kill(pr.nodes[1 - back])
        t0 = time.time()
        while time.time() < t0 + 10 and status(pr, back)["role"] == "s":
            time.sleep(0.05)
        if status(pr, back)["role"] == "s":
            force = {t: th.ask(pr.adm[back], f"PROMOTE FORCE {t}", 3)[0] for t in (term, term + 1)}
            time.sleep(1)
            print(f"{case}: 10 s after the primary was killed nobody serves; witnesses (version, term, node, degraded) = "
                  f"{pr.state()}; PROMOTE FORCE: {force}; standby still {status(pr, back)}")
            if case == "relaxed_2":
                return "never promoted"  # the old primary cannot come back either: the record names the other node
            pr.nodes[1 - back] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[1 - back])
            assert pr.nodes[1 - back].wait_for(r"^snc_server shards=", 30), pr.nodes[1 - back].text()
            until("reads", lambda: fc.request_once(pr.cli[1 - back], 1, fc.OP_GET_BALANCE, fc.oid_bytes(ids[0]), b"", 2)[0] == 0)
            assert [fc.balance(pr.cli[1 - back], oid) for oid in ids] == want
            return "never promoted; the primary started again serves every acknowledged balance"
        until("serving", lambda: status(pr, back)["role"] in ("p", "n"))
        assert [fc.balance(pr.cli[back], oid) for oid in ids] == want
        print(f"{case}: promoted {time.time() - t0:.1f} s after the kill, every acknowledged balance right")
        return "promoted"
    finally:
        for i, n in enumerate(pr.nodes):
            for x in sorted({x for x in n.text().splitlines()
                             if "promote refused" in x or ("DIAG" in x and "frame: term 0" not in x)}):
                print(f"   node {i}: {x}")
        for x in sorted({x[x.index("group"):] for w in pr.w for x in w.text().splitlines()
                         if "failover:" in x or "refused" in x}):
            print(f"   witness: {x}")
        pr.stop()


def no_witness(seeded):
    """Without --witness: node 0 returns as in plain (or seeded), node 1 is stopped (SIGSTOP), node 0 is
    promoted by hand, node 1 continues. Returns what each of the two answers to a deposit."""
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
        uuid = th.fields(th.ask(pr.adm[0], "HEALTH", 3)[0])["uuid"]
        standby(pr, 1, "--space-uuid", uuid)
        until("live", lambda: status(pr, 0)["live"] == "2")
        oid = fc.create_here(pr.cli[0])
        assert fc.deposit(pr.cli[0], oid, 1) == fc.OK
        kill(pr.nodes[0])
        assert th.ask(pr.adm[1], "PROMOTE", 3)[0] == "OK"
        until("node 1 promoted", lambda: status(pr, 1)["role"] == "p")
        if seeded:
            shutil.rmtree(f"{pr.work}/n0")
        standby(pr, 0, *(("--seed-from", f"pair-1@127.0.0.1:{pr.b + 80}") if seeded else ()))
        until("live again", lambda: status(pr, 1)["live"] == "2")
        assert fc.deposit(pr.cli[1], oid, 1) == fc.OK
        time.sleep(1)
        pr.nodes[1].signal(signal.SIGSTOP)
        assert th.ask(pr.adm[0], "PROMOTE", 3)[0] == "OK"
        until("node 0 promoted", lambda: status(pr, 0)["role"] == "p")
        pr.nodes[1].signal(signal.SIGCONT)
        time.sleep(3)
        answers = [fc.deposit(pr.cli[i], oid, 1) for i in (0, 1)]
        print(f"   node 0 {status(pr, 0)}; node 1 {status(pr, 1)}; deposit answers (0 = OK) {answers}")
        return "both acknowledge" if answers == [fc.OK, fc.OK] else "one primary"
    finally:
        for i, n in enumerate(pr.nodes):
            for x in sorted({x for x in n.text().splitlines() if "refused" in x or "fenced" in x or "withdr" in x}):
                print(f"   node {i}: {x}")
        pr.nodes[1].signal(signal.SIGCONT)
        pr.stop()


CASES = ("plain", "quick", "usual", "cleared", "seeded", "rejoin", "workaround", "no_witness", "no_witness_seeded")

if __name__ == "__main__":
    for name in sys.argv[2:] or CASES:
        print(f"{name}: RESULT {no_witness(name.endswith('seeded')) if name.startswith('no_') else run(name)}", flush=True)
