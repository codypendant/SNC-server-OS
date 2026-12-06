#!/usr/bin/env python3
"""Per-account reconciliation of a PostgreSQL outbox run's final state against its client ack log (B2 Session A).
Every account must hold start + credits - debits of its acknowledged transfers, counting the credits still queued in
the outbox as its own; an in-doubt transfer widens the account's range by one. Prints one JSON line.
Usage: outbox_reconcile.py ACKS BALANCES PENDING START
  ACKS      resp_bench --ack-log (lines: kind from to sent acked; a applied, d in doubt)
  BALANCES  lines: key-hex balance   (SELECT encode(k, 'hex'), bal FROM acct)
  PENDING   lines: key-hex amount    (SELECT encode(dst, 'hex'), sum(amt) FROM outbox GROUP BY dst)
"""
import json
import struct
import sys


def key(x):
    return struct.pack("<QQ", int(x[:16], 16), int(x[16:], 16)).hex()


def table(path):
    return {k: int(v) for k, v in (line.split() for line in open(path) if line.strip())}


def main():
    acks, bal, pend, start = sys.argv[1], table(sys.argv[2]), table(sys.argv[3]), int(sys.argv[4])
    lo, hi, kinds, created = {}, {}, {}, set()
    for line in open(acks):
        kind, a, b = line.split()[:3]
        kinds[kind] = kinds.get(kind, 0) + 1
        if kind == "c":
            created.add(key(a))
        if kind not in "ad" or int(b, 16) == 0:
            continue
        src, dst = key(a), key(b)
        for k in (src, dst):
            lo.setdefault(k, 0), hi.setdefault(k, 0)
        if kind == "a":
            for d in (lo, hi):
                d[src] -= 1
                d[dst] += 1
        else:
            lo[src] -= 1
            hi[dst] += 1
    loss = dup = short_units = over_units = 0
    first = []
    missing = sorted(created - bal.keys() - lo.keys() - pend.keys())
    for k in bal.keys() | pend.keys() | lo.keys():
        got = bal.get(k, 0) + pend.get(k, 0)
        want = (start + lo.get(k, 0), start + hi.get(k, 0))
        if k not in bal or not want[0] <= got <= want[1]:
            loss += got < want[0] or k not in bal
            dup += got > want[1]
            short_units += max(0, want[0] - got)
            over_units += max(0, got - want[1])
            if len(first) < 5:
                first.append([k, k in bal and bal[k], pend.get(k, 0), list(want)])
    print(json.dumps({"accounts": len(bal), "ack_kinds": kinds, "pending_accounts": len(pend),
                      "pending_sum": sum(pend.values()), "balance_sum": sum(bal.values()),
                      "in_doubt": kinds.get("d", 0), "short": loss, "over": dup,
                      "short_units": short_units, "over_units": over_units,
                      "missing_created": len(missing), "first": first + missing[:5]}))
    return 1 if loss or dup or missing else 0


if __name__ == "__main__":
    sys.exit(main())
