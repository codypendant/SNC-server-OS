#!/usr/bin/env python3
"""python3 late_refused.py <checkout with build/> [same|standby]: AFR-R-62 without load or failover. A withdrawal is refused for lack of
funds, so its client is told that nothing happened; its first copy, delayed on the connection the client gave up (open
before the second one, and written to only now), arrives after a deposit by someone else.
standby  the first copy went to the standby, on a connection that had answered TOPOLOGY, and arrives once it is promoted"""
import socket, struct, sys
B = sys.argv[1]
names = sys.argv[2:] or ["same", "standby"]
sys.argv = ["x", B + "/build", "none"]
sys.path.insert(0, B + "/tests")
import test_fail_closed as fc, test_health as th, test_two_copy as tc
OP_WITHDRAW = 1004


def frame(op, at, body, flags):
    return struct.pack("<IBBHIIQ16sQ", 48 + len(body), 1, flags, 0, op, 0, 1, at, 0) + body


def ask(c, data):
    c.sendall(data)
    h = b""
    while len(h) < 48 or len(h) < struct.unpack_from("<I", h)[0]:
        d = c.recv(65536)
        if not d:
            return "connection closed"
        h += d
    return struct.unpack_from("<H", h, 6)[0]


def same(pr, a, oid, at, draw):
    first, second = (socket.create_connection(("127.0.0.1", a), 5) for _ in range(2))
    for c in (first, second):
        assert ask(c, frame(fc.OP_GET_BALANCE, at, b"", 0)) == 0
    print("resend of the withdrawal, on the second connection:", ask(second, draw), "(6 is E_APP: not enough money)")
    assert fc.deposit(a, oid, 10) == fc.OK
    print("the first copy arrives:", ask(first, draw))
    return a


def standby(pr, a, oid, at, draw):
    n = pr.cli[1]
    first = socket.create_connection(("127.0.0.1", n), 5)
    print("on the connection to the standby: TOPOLOGY", ask(first, struct.pack("<IBBHIIQ16sQ", 48, 4, 0, 0, 0, 0, 1, bytes(16), 0)),
          "| the primary probe", ask(first, frame(0, bytes(16), b"", 0)), "(11 is E_STANDBY)")
    second = socket.create_connection(("127.0.0.1", a), 5)
    print("resend of the withdrawal, at the primary:", ask(second, draw), "(6 is E_APP: not enough money)")
    assert fc.deposit(a, oid, 10) == fc.OK and pr.wait_ready(20)
    tc.kill(pr.nodes[0])
    assert pr.wait_promoted(20)
    pr.rejoin(0)
    fc.wait(lambda: (tc.sent(n, 1, fc.OP_GET_BALANCE, at) or [1])[0] == 0, "node 1 serves", 60)
    first.settimeout(30)
    print("node 1 promoted; the first copy arrives there:", ask(first, draw))
    return n


for name in names:
    pr = th.Pair()
    try:
        a = pr.cli[0]
        oid = fc.create_here(a)
        at, s = fc.oid_bytes(oid), tc.Session(a).id
        draw = frame(OP_WITHDRAW, at, s + struct.pack("<Q", 1) + struct.pack("<qQ", tc.START + 5, 0), 4)
        print("==", name)
        to = globals()[name](pr, a, oid, at, draw)
        print("balance:", fc.balance(to, oid)[1], "; without the refused withdrawal:", tc.START + 10, flush=True)
    finally:
        pr.stop()
