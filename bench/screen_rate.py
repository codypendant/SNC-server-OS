#!/usr/bin/env python3
"""Closed-loop screen throughput from a resp_bench ack log: replies ('a'
applied, 'n' rejected) acknowledged in [t0 + WARMUP, t0 + WARMUP + SECONDS),
per second, where t0 is the earliest intended send of the run's operations.
resp_bench's own window counts only operations scheduled inside the window,
which a closed loop behind an unreachable --rate never reaches.
Usage: screen_rate.py ACKS WARMUP SECONDS
"""
import sys

acks, warm, secs = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
rows = [line.split() for line in open(acks)]
ops = [(int(r[3]), int(r[4]), r[0]) for r in rows if r[0] in "and"]
if not ops:
    sys.exit("no operations in the ack log")
t0 = min(s for s, _, _ in ops)
lo, hi = t0 + warm * 1e9, t0 + (warm + secs) * 1e9
n = sum(1 for _, a, k in ops if k != "d" and lo <= a < hi)
print(f"screen {n / secs:.0f} ops/s  replies {n} in {secs:g} s after {warm:g} s  in_doubt {sum(k == 'd' for *_, k in ops)}")
