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
for n, span in [(11, 1), (1, 1), (13, 4), (6, 12), (2, 16), (1, 17), (1, 73)] * 9:
    got = ports.free_ports(n, span)
    assert len(got) == n, got
    k = -(-span // ports.BLOCK)
    picks += [range(b, b + k * ports.BLOCK) for b in got]
owned = [p for r in picks for p in r]
assert len(owned) == len(set(owned)), "two picks share a port block"
assert all(ports.LO <= r.start and r.stop <= ports.HI for r in picks), "outside 20000-32000"

with socket.socket() as s:  # a live listener's block is skipped
    s.bind(("127.0.0.1", ports.LO + ports._next * ports.BLOCK + 3))
    s.listen()
    held = s.getsockname()[1]
    assert all(not (b <= held < b + ports.BLOCK) for b in ports.free_ports(1)), held
print(f"test_ports: ok ({len(picks)} picks)")
