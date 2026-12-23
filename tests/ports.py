"""Free ports for process tests, below the ephemeral range (32768 up).

A server listens on base + s for each shard s, so every base handed out owns
whole BLOCKs of ports, and this process never hands out a block twice
before cycling through all of them."""
import os
import random
import socket
import time

LO, HI, BLOCK = 20000, 32000, 16
# Where a test's own admin asks come from: no member or witness is
# configured at it, so in TLS mode they never share the 4 pending-handshake
# slots of configured addresses (tls::Acceptor::kMaxPending).
ASK_FROM = ("127.0.0.100", 0)
_N = (HI - LO) // BLOCK
_next = random.Random(os.getpid() * 7919 + time.time_ns()).randrange(_N)


def free_ports(n, span=1):
    """n bases, each starting `span` consecutive free ports (whole blocks).
    A probe is not a reservation: the caller's server must bind them."""
    global _next
    k = -(-span // BLOCK)
    assert 1 <= k <= _N, span
    bases, walked = [], 0
    while len(bases) < n:
        i = _next
        if i + k > _N:
            walked += _N - i
            i = 0
        if walked + k > _N:
            raise RuntimeError(f"no {n} free runs of {span} ports in {LO}-{HI}")
        _next = (i + k) % _N
        walked += k
        b = LO + i * BLOCK
        try:
            for p in range(b, b + k * BLOCK):
                with socket.socket() as s:
                    s.bind(("0.0.0.0", p))
        except OSError:
            continue
        bases.append(b)
    return bases


def listening(pid):
    """The TCP ports pid itself listens on (/proc/net/tcp)."""
    socks = set()
    for fd in os.listdir(f"/proc/{pid}/fd"):
        try:
            socks.add(os.readlink(f"/proc/{pid}/fd/{fd}"))
        except OSError:
            pass
    with open("/proc/net/tcp") as f:
        return {int(r[1].split(":")[1], 16) for r in (line.split() for line in f)
                if r[3] == "0A" and f"socket:[{r[9]}]" in socks}


def serving(proc, ports, timeout=60):
    """proc (a Popen) itself listens on every port: not just anyone answering there."""
    end = time.time() + timeout
    while time.time() < end and proc.poll() is None:
        try:
            if set(ports) <= listening(proc.pid):
                return True
        except OSError:
            pass
        time.sleep(0.05)
    return False
