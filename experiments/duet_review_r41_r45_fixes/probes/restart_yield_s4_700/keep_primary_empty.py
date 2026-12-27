#!/usr/bin/env python3
"""Duet probe for #700 runbook step 3 (keep the primary's copy after a conflict hold), not run by the PR.
Setup as y17: case3, node 0 serves alone with --resume-single-copy 0 (3 more deposits), node 0 killed,
node 1 back: node 0 exits 10 (hold). Then the runbook: stop both, clear node 1's directory, remove
ha-hold, start node 0 with --resume-single-copy 0, seed node 1, READY, one deposit, kill node 0,
node 1 promoted with node 0's balance + 1."""
import os, shutil, signal, sys, time
sys.path.insert(0, sys.argv[1] + "/tests"); sys.argv = [sys.argv[0], sys.argv[2]]
import test_restart_yield as ty, test_health as th, test_fail_closed as fc
pr = th.Pair()
try:
    oid, _ = ty.case3(pr)
    pr.nodes[1].signal(signal.SIGSTOP)
    pr.nodes[0] = ty.start0(pr, ("--resume-single-copy", "0"))
    assert th.wait_port(pr.cli[0], 60, pr.nodes[0]), pr.nodes[0].text()
    assert pr.nodes[0].wait_for(r"witness: granted", 30)
    for _ in range(3):
        assert fc.deposit(pr.cli[0], oid, 100) == fc.OK
    keep = fc.balance(pr.cli[0], oid)[1]
    ty.kill(pr.nodes[0]); pr.nodes[1].signal(signal.SIGCONT)
    out = ty.exits(pr, 10); print("hold: exit 10")
    # runbook step 3 at f16369a8, keep the primary's copy: empty standby first, no override
    ty.kill(pr.nodes[1]); shutil.rmtree(f"{pr.work}/n1")
    pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1])
    time.sleep(2)
    os.remove(f"{pr.work}/n0/ha-hold")
    print("record before start:", pr.state(), "space-uuid in args1:", "--space-uuid" in pr.args[1])
    pr.nodes[0] = ty.start0(pr)
    ok = th.wait_port(pr.cli[0], 60, pr.nodes[0])
    print("node 0 serves without override:", ok, "" if ok else pr.nodes[0].text()[-800:])
    assert ok
    got = fc.balance(pr.cli[0], oid)[1]; print(f"balance {got} (kept copy {keep})"); assert got == keep
    r = pr.wait_ready(90); print("READY:", r, pr.state())
    if not r: print(pr.nodes[1].text()[-800:])
    assert r
    assert fc.deposit(pr.cli[0], oid, 1) == fc.OK; assert pr.wait_ready(10)
    ty.kill(pr.nodes[0])
    p = pr.wait_promoted(60); print("promoted:", p, pr.state()); assert p
    got = fc.balance(pr.cli[1], oid)[1]; print(f"node 1 balance {got} (want {keep + 1})"); assert got == keep + 1
    print("RESULT: keep-the-primary path kept every acknowledged write of the kept copy")
finally:
    pr.stop()
