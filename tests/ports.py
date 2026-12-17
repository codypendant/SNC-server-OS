"""Free ports for process tests, below the ephemeral range (32768 up).

A server listens on base + s for each shard s, so every base handed out owns
whole BLOCKs of ports, and this process never hands out a block twice
before cycling through all of them."""
import os
import random
import socket
import time

LO, HI, BLOCK = 20000, 32000, 16
_N = (HI - LO) // BLOCK
_next = random.Random(os.getpid() * 7919 + time.time_ns()).randrange(_N)


def free_ports(n, span=1):
    """n bases, each starting `span` consecutive free ports (whole blocks)."""
    global _next
    k = -(-span // BLOCK)
    assert 1 <= k <= _N, span
    bases = []
    for _ in range(_N):
        if len(bases) == n:
            return bases
        i = _next
        _next = (i + k) % _N
        if i + k > _N:
            continue
        b = LO + i * BLOCK
        try:
            for p in range(b, b + k * BLOCK):
                with socket.socket() as s:
                    s.bind(("0.0.0.0", p))
        except OSError:
            continue
        bases.append(b)
    if len(bases) == n:
        return bases
    raise RuntimeError(f"no {n} free runs of {span} ports in {LO}-{HI}")
