#!/usr/bin/env python3
"""Reconciles a Restate load's ack log against the store, request by request (diagnostic, not a gate).
Starts restate-server and the service on $DLW_MNT/restate, waits until no invocation is pending, reads every
balance, and checks each account against START plus its applied changes ('a'), within its changes in doubt
('d': answered in doubt, or sent and never answered, which resp_bench logs as pending). Prints one JSON line.
  restate_reconcile.py RESTATE_DIR ACKS START_BALANCE
"""
import json
import os
import sys
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import restate  # noqa: E402

rdir, acks, start = sys.argv[1], sys.argv[2], int(sys.argv[3])
want, down, up, kinds, ids = Counter(), Counter(), Counter(), Counter(), set()
pending_dep = 0
for line in open(acks):
    k, frm, to, _, acked = line.split()
    kinds[k] += 1
    if k == "o":
        continue
    ids.add(frm)
    xfer = int(to, 16) != 0
    if k == "a":
        want[frm] += -1 if xfer else 1
        if xfer:
            want[to] += 1
    elif k == "d":
        pending_dep += not xfer and acked == "0"
        if xfer:
            down[frm] += 1
            up[to] += 1
        else:
            up[frm] += 1
procs = restate.server(rdir)
try:
    restate.wait_serving()
    left, waited = restate.delivered()
    got = restate.balances()
finally:
    restate.stop(procs)
bad = [x for x in ids if not start + want[x] - down[x] <= got.get(restate.key(x), -1) <= start + want[x] + up[x]]
extra = sum(got.get(restate.key(x), 0) for x in ids) - sum(start + want[x] for x in ids)
print(json.dumps({"ack lines": dict(kinds), "accounts": len(ids), "pending after wait": left, "waited s": waited,
                  "outside doubt bounds": len(bad), "store minus acked": extra,
                  "deposits never answered": pending_dep, "examples": sorted(bad)[:5]}))
sys.exit(1 if bad or left else 0)
