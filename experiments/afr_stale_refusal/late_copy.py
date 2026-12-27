#!/usr/bin/env python3
"""python3 late_copy.py <checkout with build/> [same|standby|order ...]: an earlier, unanswered copy of a deposit reaches a
primary WITH authority after its resend was refused plain E_OVERLOADED. The relay holds that copy as a slow network would;
the client has closed its connection.
same     the copy was sent to the refusing node
standby  the copy was sent to the standby, which is then promoted
order    control: the client's new request is applied before the copy arrives"""
import os, socket, struct, sys, threading, time
B = sys.argv[1]
names = sys.argv[2:] or ["same", "standby", "order"]
sys.argv = ["x", B + "/build", "none"]
sys.path.insert(0, B + "/tests")
import test_fail_closed as fc, test_health as th, test_two_copy as tc
CENT = struct.pack("<qQ", 1, 0)


class Late:
    """Takes one connection's bytes; delivers them to `port` on release()."""
    def __init__(self, port, data):
        with socket.create_server(("127.0.0.1", 0)) as l:
            with socket.create_connection(l.getsockname()) as c:
                c.sendall(data)
            s, _ = l.accept()
        self.port, self.data = port, b""
        while d := s.recv(4096):
            self.data += d

    def release(self):
        with socket.create_connection(("127.0.0.1", self.port), 5) as s:
            s.sendall(self.data)
            s.shutdown(socket.SHUT_WR)
            s.settimeout(10)
            return s.recv(48)


def status(h):
    return struct.unpack_from("<H", h, 6)[0]


def emits(adm):
    return int(th.fields(th.ask(adm, "GAUGES 0", 3)[0])["s0.emits_now"])


def run(name):
    pr = th.Pair(proxied=True)
    try:
        a, n = pr.cli
        oid = fc.create_here(a)
        at, s = fc.oid_bytes(oid), tc.Session(a).id
        dep = lambda port, seq, t=5: tc.sent(port, 1, fc.OP_DEPOSIT, at, CENT, s, seq, timeout=t)
        body = s + struct.pack("<Q", 1) + CENT
        copy = Late(n if name == "standby" else a,
                    struct.pack("<IBBHIIQ16sQ", 48 + len(body), 1, 4, 0, fc.OP_DEPOSIT, 0, 1, at, 0) + body)
        tc.cut_with_backlog(pr, pr.proxies[3:5])  # both standby links; the witnesses still reach the node
        r = dep(a, 1)
        print(f"== {name}: {emits(pr.adm[0])} follow-ups; a read: {tc.sent(a, 1, fc.OP_GET_BALANCE, at)[0]}; resend of seq 1:",
              r[:2], flush=True)
        assert r[:2] == (tc.E_OVERLOADED, False)
        for p in pr.proxies[3:5]:
            p.heal()
        fc.wait(lambda: emits(pr.adm[0]) < 1024, "drained", 60)
        assert pr.wait_ready(60)
        to = a
        if name == "standby":
            tc.kill(pr.nodes[0])
            assert pr.wait_promoted(20)
            to = n
            pr.rejoin(0)
            fc.wait(lambda: (tc.sent(n, 1, fc.OP_GET_BALANCE, at) or [1])[0] == 0, "node 1 serves", 60)
        if name == "order":
            print("   sent again as seq 2:", dep(to, 2, 30)[:2])
            print("   the copy of seq 1 arrives:", status(copy.release()))
        else:
            h = copy.release()
            print("   the copy of seq 1 arrives:", status(h) if h else "no answer")
            print("   sent again as seq 2:", dep(to, 2, 60)[:2])
        time.sleep(1)
        print("   deposits in the balance for ONE deposit:", fc.balance(to, oid)[1] - tc.START, flush=True)
    finally:
        pr.stop()


for x in names:
    run(x)
