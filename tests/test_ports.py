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
    base = ports.free_ports(1)[0]  # free now: the next block may hold an earlier test's port
    s.bind(("127.0.0.1", base + 3))
    s.listen()
    held = s.getsockname()[1]
    ports._next = (base - ports.LO) // ports.BLOCK
    assert all(not (b <= held < b + ports.BLOCK) for b in ports.free_ports(1)), held


class FakeSocket:  # a small pool with chosen ports taken, no real binds
    busy = set()

    def __init__(self, *a):
        pass

    def __enter__(self):
        return self

    def __exit__(self, *a):
        pass

    def bind(self, addr):
        if addr[1] in FakeSocket.busy:
            raise OSError(98, "in use")


class FakeModule:
    socket = FakeSocket


real_socket, real_n = ports.socket, ports._N
ports.socket = FakeModule
try:
    def blocks(got, span):
        k = -(-span // ports.BLOCK)
        return [(b - ports.LO) // ports.BLOCK + j for b in got for j in range(k)]

    def exhausted(n, span):
        try:
            ports.free_ports(n, span)
        except RuntimeError:
            return True
        return False

    ports._N = 10
    for start in range(10):  # every start, wrap included: one call never overlaps itself
        for span in [1, 17, 33, 49, 160]:
            k = -(-span // ports.BLOCK)
            most = (10 - start) // k + start // k  # the run that would cross the end restarts at 0
            ports._next = start
            got = blocks(ports.free_ports(most, span), span)
            assert len(got) == len(set(got)), (start, span, got)
            ports._next = start
            assert exhausted(most + 1, span), (start, span)

    ports._next = 8  # mixed spans across calls, from near the end
    got = []
    for span in [17, 1, 33, 1, 17]:
        got += blocks(ports.free_ports(1, span), span)
    assert len(got) == len(set(got)) == 9, got

    FakeSocket.busy = {ports.LO + 3 * ports.BLOCK + 5}  # block 3 taken
    ports._next = 2
    got = blocks(ports.free_ports(2, 17), 17)
    assert 3 not in got and len(got) == len(set(got)), got
    ports._next = 0
    assert exhausted(5, 17)  # 0-1, 2-3 (busy), 4-5, 6-7, 8-9: four free runs
finally:
    ports.socket, ports._N = real_socket, real_n
print(f"test_ports: ok ({len(picks)} picks)")
