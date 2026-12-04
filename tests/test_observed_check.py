#!/usr/bin/env python3
"""A balance a probe read saw before the mark must survive it (snc.py "o" lines,
seen_bad).

One transfer of one cent from S to the probe account P is in doubt at the mark,
so P may hold 1000 or 1001, unless a read saw 1001 before the mark.
"""
import os
import sys
import tempfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "bench", "durability"))
import snc  # noqa: E402

P, S, ZERO = "0000000000000001%016x" % 7, "0000000000000001%016x" % 1, "0" * 32
MARK = 100


def bad(p_bal, seen_at):
    log = f"c {P} {ZERO} 0 10\nc {S} {ZERO} 0 10\nd {S} {P} 20 0\n"
    if seen_at is not None:
        log += f"o {P} {1001:032x} 21 {seen_at}\n"
    with tempfile.NamedTemporaryFile("w", delete=False) as f:
        f.write(log)
    try:
        acc, total, _ = snc.bounds(f.name, MARK, MARK + 10, 1000, MARK + 10)
    finally:
        os.remove(f.name)
    got = {P: p_bal, S: 2000 - p_bal}
    return snc.judge(acc, total, got, 1000) + snc.seen_bad(acc, got)


cases = [
    ("no read, credit lost", 1000, None, True),
    ("credit seen before the mark and kept", 1001, 30, True),
    ("credit seen before the mark, then lost", 1000, 30, False),
    ("credit seen after the mark, then lost", 1000, 200, True),
]
fails = []
for name, bal, seen_at, ok in cases:
    b = bad(bal, seen_at)
    print(f"{name}: {b or 'ok'}")
    if (not b) != ok:
        fails.append(name)
print("FAIL " + ", ".join(fails) if fails else "PASS")
sys.exit(1 if fails else 0)
