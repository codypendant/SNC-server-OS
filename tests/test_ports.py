#!/usr/bin/env python3
"""tests/ports.py: no two bases handed out in one process share a port block,
so a server's base + shard ports never land on another pick (CI failures
"bind ...: Address already in use", "timed out: node 1 up")."""
import os
import socket
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ports  # noqa: E402

picks = []
for n, span in [(11, 1), (1, 1), (13, 4), (6, 12), (2, 16)] * 9:
    got = ports.free_ports(n, span)
    assert len(got) == n, got
    picks += got
blocks = [range(b, b + ports.BLOCK) for b in picks]
owned = [p for r in blocks for p in r]
assert len(owned) == len(set(owned)), "two picks share a port block"
assert all(ports.LO <= b and b + ports.BLOCK <= ports.HI for b in picks), "outside 20000-32000"

with socket.socket() as s:  # a live listener's block is skipped
    s.bind(("127.0.0.1", ports.LO + ports._next * ports.BLOCK + 3))
    s.listen()
    held = s.getsockname()[1]
    assert all(not (b <= held < b + ports.BLOCK) for b in ports.free_ports(1)), held

try:
    ports.free_ports(1, ports.BLOCK + 1)
    raise SystemExit("a span over BLOCK was accepted")
except AssertionError:
    pass
print(f"test_ports: ok ({len(picks)} picks)")
