#!/usr/bin/env python3
"""Duet attacks on PR #778 (AFR-R-62). python3 attack.py <checkout with build/> [names]"""
import socket, struct, sys, time
B = sys.argv[1]
names = sys.argv[2:] or ["three", "legit", "inflight", "promoted"]
sys.argv = ["x", B + "/build", "none"]
sys.path.insert(0, B + "/tests")
import test_fail_closed as fc, test_health as th, test_two_copy as tc
OP_WITHDRAW, OP_DEPOSIT = 1004, fc.OP_DEPOSIT
CLOSED = "closed"

def frame(op, at, body, flags, kind=1):
    return struct.pack("<IBBHIIQ16sQ", 48 + len(body), kind, flags, 0, op, 0, 1, at, 0) + body

def seq(s, n, args):
    return s + struct.pack("<Q", n) + args

def read1(c):
    h = b""
    while len(h) < 48 or len(h) < struct.unpack_from("<I", h)[0]:
        try:
            d = c.recv(65536)
        except (ConnectionError, socket.timeout):
            return CLOSED
        if not d:
            return CLOSED
        h += d
    return struct.unpack_from("<H", h, 6)[0]

def ask(c, data):
    try:
        c.sendall(data)
    except ConnectionError:
        return CLOSED
    return read1(c)

def conn(p):
    c = socket.create_connection(("127.0.0.1", p), 5); c.settimeout(10); return c

def three(pr, a, oid, at):
    s = tc.Session(a).id
    draw = frame(OP_WITHDRAW, at, seq(s, 1, struct.pack("<qQ", tc.START + 5, 0)), 4)
    c1, c2, c3 = conn(a), conn(a), conn(a)
    for c in (c1, c2, c3):
        assert ask(c, frame(fc.OP_GET_BALANCE, at, b"", 0)) == 0
    r2 = ask(c2, draw)   # first resend, refused
    r3 = ask(c3, draw)   # second resend (third connection), refused
    assert fc.deposit(a, oid, 10) == fc.OK
    late2 = ask(c2, draw); late1 = ask(c1, draw)
    nxt = ask(c3, frame(OP_DEPOSIT, at, seq(s, 2, struct.pack("<qQ", 1, 0)), 4))
    bal = fc.balance(a, oid)[1]
    print(f"three: c2 resend {r2}, c3 resend {r3}; late on c2: {late2}, late on c1: {late1}; c3 seq2 deposit {nxt}; balance {bal} (want {tc.START+11})")
    return bal == tc.START + 11 and late1 == CLOSED and late2 == CLOSED and nxt == 0

def legit(pr, a, oid, at):
    # session opened on c1 (OPEN is not sequenced), used on c2; then c1
    c1 = conn(a)
    st, _, s, _ = fc.request(a, 7, 0)  # session via another connection (as tc.Session)
    c2 = conn(a)
    assert ask(c1, frame(fc.OP_GET_BALANCE, at, b"", 0)) == 0
    r = ask(c2, frame(OP_DEPOSIT, at, seq(s, 1, struct.pack("<qQ", 1, 0)), 4))
    u = ask(c1, frame(fc.OP_GET_BALANCE, at, b"", 0))
    q = ask(c1, frame(OP_DEPOSIT, at, seq(s, 2, struct.pack("<qQ", 1, 0)), 4))
    # a second session on the old connection is unaffected by the first's mark
    s2 = tc.Session(a).id
    c3 = conn(a)
    q2 = ask(c3, frame(OP_DEPOSIT, at, seq(s2, 1, struct.pack("<qQ", 1, 0)), 4))
    print(f"legit: seq1 on newer c2 {r}; unsequenced read on older c1 {u}; seq2 on older c1 {q}; another session on c3 {q2}")
    return r == 0 and q == CLOSED and q2 == 0

def inflight(pr, a, oid, at):
    # one connection carries two sessions; a request of S2 is answered (pipelined) just before S1's late copy closes it
    s1, s2 = tc.Session(a).id, tc.Session(a).id
    old, new = conn(a), conn(a)
    assert ask(old, frame(fc.OP_GET_BALANCE, at, b"", 0)) == 0
    assert ask(new, frame(OP_DEPOSIT, at, seq(s1, 1, struct.pack("<qQ", 1, 0)), 4)) == 0
    old.sendall(frame(OP_DEPOSIT, at, seq(s2, 1, struct.pack("<qQ", 100, 0)), 4) + frame(OP_DEPOSIT, at, seq(s1, 1, struct.pack("<qQ", 1, 0)), 4))
    got = read1(old)
    b1 = fc.balance(a, oid)[1]
    again = ask(conn(a), frame(OP_DEPOSIT, at, seq(s2, 1, struct.pack("<qQ", 100, 0)), 4))
    print(f"inflight: S2's deposit pipelined before S1's late copy on the old connection: answer {got}; balance {b1} (S2's 100 applied: {b1 == tc.START + 101}); S2 resent on a new connection: {again}")
    return True

def promoted(pr, a, oid, at):
    n = pr.cli[1]
    s = tc.Session(a).id
    assert ask(conn(a), frame(OP_DEPOSIT, at, seq(s, 1, struct.pack("<qQ", 1, 0)), 4)) == 0
    sb_old = conn(n)  # accepted while a standby
    assert pr.wait_ready(20)
    tc.kill(pr.nodes[0]); assert pr.wait_promoted(20); pr.rejoin(0)
    fc.wait(lambda: (tc.sent(n, 1, fc.OP_GET_BALANCE, at) or [1])[0] == 0, "node 1 serves", 60)
    newer = conn(n)
    r2 = ask(newer, frame(OP_DEPOSIT, at, seq(s, 2, struct.pack("<qQ", 1, 0)), 4))
    sb_old.settimeout(30)
    r3 = ask(sb_old, frame(OP_DEPOSIT, at, seq(s, 3, struct.pack("<qQ", 1, 0)), 4))
    r4 = ask(newer, frame(OP_DEPOSIT, at, seq(s, 3, struct.pack("<qQ", 1, 0)), 4))
    bal = fc.balance(n, oid)[1]
    print(f"promoted: seq2 on a connection made after promotion {r2}; seq3 on the one made while standby {r3}; seq3 on the newer {r4}; balance {bal} (want {tc.START+3})")
    return r2 == 0 and r3 == CLOSED and r4 == 0 and bal == tc.START + 3

ok = True
for name in names:
    pr = th.Pair()
    try:
        a = pr.cli[0]
        oid = fc.create_here(a)
        at = fc.oid_bytes(oid)
        res = globals()[name](pr, a, oid, at)
        print("==", name, "PASS" if res else "FAIL", flush=True)
        ok &= bool(res)
    finally:
        pr.stop()
print("attack:", "OK" if ok else "FAIL")
