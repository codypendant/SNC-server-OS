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
t0, acked, doubt = None, [], 0
for line in open(acks):
    k, _, _, sent, ack = line.split()
    if k not in "and":
        continue
    t0 = int(sent) if t0 is None else min(t0, int(sent))
    if k == "d":
        doubt += 1
    else:
        acked.append(int(ack))
if t0 is None:
    sys.exit("no operations in the ack log")
lo, hi = t0 + warm * 1e9, t0 + (warm + secs) * 1e9
n = sum(1 for a in acked if lo <= a < hi)
print(f"screen {n / secs:.0f} ops/s  replies {n} in {secs:g} s after {warm:g} s  in_doubt {doubt}")
