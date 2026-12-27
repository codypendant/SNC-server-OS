#!/usr/bin/env python3
"""Duet probe for #721 at de4b303c (Codex's second source finding): t7c with a shard-count increase 2 -> 4.
K sessions on shard 0, each with its own account on shard 0: seq 1 OK on two copies; standby killed; seq 2 sent and
left waiting; primary killed; restarted alone with --resume-single-copy 0 at 4 shards. Each seq 2 is resent to every
client port. An immediate OK (replayed) while the standby is still gone is a one-copy durable OK."""
import os, sys, time, tempfile
REPO, BUILD = sys.argv[1], sys.argv[2]
sys.path.insert(0, REPO + "/tests"); sys.argv = [sys.argv[0], BUILD]
import test_baseline_ha as ha, test_two_copy as tc, test_fail_closed as fc
K = int(os.environ.get("K", "16"))
work = tempfile.mkdtemp(prefix="duet-growth-")
g = ha.Group(f"{work}/r", shards=2); os.makedirs(g.work)
try:
    g.start()
    pairs = []
    for i in range(K):
        oid = fc.create_here(g.p_cli)
        s = tc.Session(g.p_cli)
        assert s.deposit(g.p_cli, oid, 1) == (fc.OK, False)
        pairs.append((s, oid))
    g.sb.signal(9); g.sb.p.wait(timeout=30)
    for s, oid in pairs:
        assert s.deposit(g.p_cli, oid, 2, 1) is None
    assert g.prim.wait_for(r"witness: NOT READY recorded", 20), g.prim.text()
    time.sleep(0.5)
    g.prim.signal(9); g.prim.p.wait(timeout=30)
    g.start_primary(shards=2, wait=True, extra=("--resume-single-copy", "0"))
    assert ha.af.wait_port(g.p_cli, 30)
    res = {}
    for i, (s, oid) in enumerate(pairs):
        got = []
        for p in range(4):
            r = s.deposit(g.p_cli + p, oid, 2, 1.5)
            got.append(r)
        res[i] = got
    ok = [i for i, g_ in res.items() if any(r and r[0] == fc.OK for r in g_)]
    held = [i for i, g_ in res.items() if any(r is None for r in g_)]
    exp = [i for i, g_ in res.items() if any(r and r[0] == 20 for r in g_)]
    print(f"K={K}: one-copy OK on resend: {len(ok)} {ok}; held (no answer): {len(held)}; E_SESSION_EXPIRED: {len(exp)}")
    print("RESULT:", "ONE-COPY OK (reproduced)" if ok else "no one-copy OK")
finally:
    for p in (g.prim, g.sb, g.w):
        try: p.signal(9)
        except Exception: pass
