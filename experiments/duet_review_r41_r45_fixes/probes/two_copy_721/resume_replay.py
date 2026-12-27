#!/usr/bin/env python3
"""Duet probe for #721 (Codex's source finding): t7a + t3. Session seq 1 acknowledged on two copies; standby killed;
seq 2 sent, waits (NOT READY recorded); primary killed; primary restarted with --resume-single-copy 0, standby still
down; seq 2 resent on the original session. Under TC-2 it must NOT be answered OK until a second copy holds it."""
import sys, time
sys.path.insert(0, sys.argv[1] + "/tests"); sys.argv = [sys.argv[0], sys.argv[2]]
import test_two_copy as tc, test_health as th, test_fail_closed as fc
pr = th.Pair()
try:
    oid, _ = tc.accounts(pr.cli[0])
    s = tc.Session(pr.cli[0])
    assert s.deposit(pr.cli[0], oid, 1) == (fc.OK, False)
    tc.kill(pr.nodes[1])
    assert s.deposit(pr.cli[0], oid, 2, 2) is None
    tc.recorded(pr)
    tc.kill(pr.nodes[0])
    pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0] + ["--resume-single-copy", "0"])
    assert th.wait_port(pr.cli[0], 30, pr.nodes[0]), pr.nodes[0].text()
    r = s.deposit(pr.cli[0], oid, 2, 5)
    st = th.fields(th.ask(pr.adm[0], "STATUS", 2)[0])
    print("resend of seq 2 with the standby still down:", r, "| STATUS achievable", st.get("achievable"), "live", st.get("live"))
    print("RESULT:", "ONE-COPY OK (finding reproduced)" if r and r[0] == fc.OK else "no OK (held)")
finally:
    pr.stop()
