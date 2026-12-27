#!/usr/bin/env python3
"""Duet probe for #721 at c4eb1842 (Fable's reported limit, Codex's blocker): 2-shard pair, 20 accounts with
acknowledged deposits; standby killed; primary killed; primary restarted alone at 4 shards (--resume-single-copy 0);
the standby's directory cleared and the standby started at 4 shards WITHOUT --seed-from (SEED=1 adds it: control).
Once the primary is READY again, one more deposit per account (acknowledged on two copies). Then the primary is killed
and the witness promotes the standby. Count balances on the promoted node that equal what was acknowledged."""
import os, shutil, sys, time, tempfile
REPO, BUILD = sys.argv[1], sys.argv[2]
sys.path.insert(0, REPO + "/tests"); sys.argv = [sys.argv[0], BUILD]
import test_baseline_ha as ha, test_fail_closed as fc
SEED = os.environ.get("SEED") == "1"
work = tempfile.mkdtemp(prefix="duet-unseeded-")
g = ha.Group(f"{work}/r", shards=2); os.makedirs(g.work)
try:
    g.start()
    ids = [fc.create_here(g.p_cli) for _ in range(20)]
    for i in ids:
        assert fc.deposit(g.p_cli, i, 5) == fc.OK
    want = {i: fc.balance(g.p_cli, i)[1] for i in ids}
    g.sb.signal(9); g.sb.p.wait(timeout=30)
    import test_two_copy as tc
    try:
        tc.until(g.p_adm, ("2", "ha", "0", "0"), "pair ha before the kill", 60)
    except AssertionError as e:
        print("not ha:", e)
    print("primary STATUS:", ha.af.ask(g.p_adm, "STATUS"))
    time.sleep(1)
    g.prim.signal(9); g.prim.p.wait(timeout=30)
    (seed,) = ha.af.free_ports(1)
    g.start_primary(shards=4, wait=True, extra=("--resume-single-copy", "0", "--seed-port", str(seed)))
    assert ha.af.wait_port(g.p_cli, 30)
    shutil.rmtree(f"{g.work}/s")
    g.shards = 4
    g.start_standby(*(["--seed-from", f"127.0.0.1:{seed}"] if SEED else []))
    end = time.time() + 90
    ok = 0
    for i in ids:
        while time.time() < end:
            if fc.deposit(g.p_cli, i, 1) == fc.OK:
                want[i] += 1; ok += 1; break
            time.sleep(0.2)
    print(f"seed={SEED}: deposits acknowledged after the standby came back: {ok} of 20")
    time.sleep(1)
    g.prim.signal(9); g.prim.p.wait(timeout=30)
    end = time.time() + 60
    while time.time() < end and fc.balance(g.s_cli, ids[0])[0] != fc.OK:
        time.sleep(0.2)
    print("sample:", [(fc.balance(g.s_cli, i), want[i]) for i in ids[:3]], "| sb HEALTH:", ha.af.ask(g.s_adm, "HEALTH"))
    right = sum(1 for i in ids if fc.balance(g.s_cli, i) == (fc.OK, want[i]))
    print(f"seed={SEED}: on the promoted node, {right} of 20 balances equal the acknowledged value")
finally:
    for p in (g.prim, g.sb, g.w):
        try: p.signal(9)
        except Exception: pass
