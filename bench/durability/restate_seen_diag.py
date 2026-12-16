#!/usr/bin/env python3
"""Diagnostic (branch only): before restate.py check judges a replayed mark, read the store with the service down and,
for every account below what a probe read saw before the mark, print its observations, transfers into it, and the
invocations still pending at the mark. Always exits 0.  restate_seen_diag.py RESTATE_DIR ACKS START"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import restate  # noqa: E402
import snc  # noqa: E402

rdir, acks, start = sys.argv[1], sys.argv[2], int(sys.argv[3])
t0, t1 = int(os.environ["DLW_MARK_NS"]), int(os.environ["DLW_MARK_END_NS"])
acc, _, _ = snc.bounds(acks, t0, t1, start, int(os.environ.get("DLW_IMAGE_END_NS", t1)))
procs = restate.server(rdir, service=False)
try:
    first = restate.pick(restate.settled(), sorted(acc))
    try:
        pend = restate.query("SELECT target_service_key AS k, target_handler_name AS h, status FROM sys_invocation "
                             "WHERE status <> 'completed'")
    except RuntimeError as e:
        pend = [{"error": str(e)}]
finally:
    restate.stop(procs)
bad = {x for x, *_ in snc.seen_bad(acc, first)}
print(f"SEENDIAG mark {t0} window_us {(t1 - t0) // 1000} pending {len(pend)} bad {len(bad)}", flush=True)
if bad:
    rel = lambda t: round((int(t) - t0) / 1e6, 1) if int(t) else None  # noqa: E731
    lines = {x: [] for x in bad}
    for ln in open(acks):
        k, a, b, sent, acked = ln.split()
        for x in bad:
            if a == x and k == "o" or b == x and k in "adn":
                lines[x].append([k, a[-4:], rel(sent), rel(acked), int(b, 16) if k == "o" else None])
    for x in sorted(bad):
        key = restate.key(x)
        print("SEENDIAG " + json.dumps({"acct": x[-4:], "first": first[x], "seen": acc[x][4], "acked_base": acc[x][1],
                                         "pending": [p for p in pend if p.get("k") == key],
                                         "ops_ms_from_mark": [y for y in lines[x] if y[3] is None or y[3] > -3000]}),
              flush=True)
