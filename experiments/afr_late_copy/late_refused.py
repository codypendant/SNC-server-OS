#!/usr/bin/env python3
"""python3 late_refused.py <checkout with build/>: AFR-R-62 without load or failover. A withdrawal is refused for lack of
funds, so its client is told that nothing happened; its first copy, delayed on the connection the client gave up (open
before the second one, and written to only now), arrives after a deposit by someone else."""
import socket, struct, sys
B = sys.argv[1]
sys.argv = ["x", B + "/build", "none"]
sys.path.insert(0, B + "/tests")
import test_fail_closed as fc, test_health as th, test_two_copy as tc
OP_WITHDRAW = 1004


def frame(op, at, body, flags):
    return struct.pack("<IBBHIIQ16sQ", 48 + len(body), 1, flags, 0, op, 0, 1, at, 0) + body


def ask(c, data):
    c.sendall(data)
    h = b""
    while len(h) < 48:
        d = c.recv(4096)
        if not d:
            return "connection closed"
        h += d
    return struct.unpack_from("<H", h, 6)[0]


pr = th.Pair()
try:
    a = pr.cli[0]
    oid = fc.create_here(a)
    at, s = fc.oid_bytes(oid), tc.Session(a).id
    draw = frame(OP_WITHDRAW, at, s + struct.pack("<Q", 1) + struct.pack("<qQ", tc.START + 5, 0), 4)
    first, second = (socket.create_connection(("127.0.0.1", a), 5) for _ in range(2))
    for c in (first, second):
        assert ask(c, frame(fc.OP_GET_BALANCE, at, b"", 0)) == 0
    print("resend of the withdrawal, on the second connection:", ask(second, draw), "(6 is E_APP: not enough money)")
    assert fc.deposit(a, oid, 10) == fc.OK
    print("the first copy arrives:", ask(first, draw))
    print("balance:", fc.balance(a, oid)[1], "; without the refused withdrawal:", tc.START + 10)
finally:
    pr.stop()
