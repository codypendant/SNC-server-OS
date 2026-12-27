#!/usr/bin/env python3
"""Primary lease with real processes (docs/AFR_PRIMARY_LEASE_DESIGN.md):
b1  node 0 cut off from everything: once node 1 is promoted and holds newer
    deposits, node 0 answers no read (B1), and refuses a delete, a create and
    an index lookup; node 1 acknowledges the deposits once node 0 rejoins;
b3  only the replication link cut: node 0 answers E_STALE once its lease
    ends, then serves reads again once NOT READY is on record (A2), and is
    not replaced (B3); a deposit waits until the link is back;
b5  the upgrade cutover (5.6): standby then primary stopped, the standby
    restarted first and the primary only past failover_ms: no two nodes
    answer at once, and the roles end as the witnesses chose them. b5
    stops the primary at once (READY stays on record: node 1 is promoted),
    b5d once its DEGRADE is chosen (NOT READY: node 1 stays standby)."""
import signal
import socket
import struct
import sys
import threading
import time

import test_fail_closed as fc
import test_health as th
import test_two_copy as tc

READ_S = 2.0


CONNS = {}


def read(port, oid):
    """One balance read on a kept connection per port: tens of thousands of
    short connections would fill the ephemeral ports other tests bind."""
    try:
        c = CONNS.get(port) or CONNS.setdefault(port, socket.create_connection(("127.0.0.1", port), 2))
        c.settimeout(2)
        c.sendall(struct.pack("<IBBHIIQ16sQ", 48, 1, 0, 0, fc.OP_GET_BALANCE, 0, 1, fc.oid_bytes(oid), 0))
        buf = b""
        while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf, 0)[0]:
            chunk = c.recv(65536)
            if not chunk:
                raise ConnectionError("closed")
            buf += chunk
    except OSError:
        if port in CONNS:
            CONNS.pop(port).close()
        raise
    st = struct.unpack_from("<H", buf, 6)[0]
    return st, (int.from_bytes(buf[48:56], "little", signed=True) if st == fc.OK else None)


def b1(extra=()):
    pr = th.Pair(proxied=True, extra=extra)
    try:
        ids = [fc.create_here(pr.to0_cli) for _ in range(8)]
        old = {i: fc.balance(pr.to0_cli, i)[1] for i in ids}
        assert pr.nodes[0].wait_for(r"standby back in sync", 30), pr.nodes[0].text()
        for x in pr.proxies:
            x.cut()
        assert pr.wait_promoted(th.FAILOVER_MS / 1000 + 10), "node 1 never promoted"
        writes = []  # node 1 has them, and waits for a second copy
        for i in ids:  # one at a time: a node admits 4 TLS handshakes at once from an address
            writes.append(tc.Deposit(pr.cli[1], i))
            fc.wait(lambda: int(tc.shown(pr.adm[1])[2]) >= len(writes), "node 1 holds the deposits")
        stale = refused = 0
        t_end = time.time() + READ_S
        while time.time() < t_end:
            for i in ids:
                st, _ = read(pr.cli[0], i)
                stale += st == fc.OK
                refused += st == fc.E_STALE
        assert stale == 0 and refused > 0, (stale, refused)
        # Create, delete and index lookup pass the same gate: a delete of an
        # object node 0 does not hold would otherwise answer E_NOT_FOUND.
        new = bytes(x ^ 1 for x in fc.oid_bytes(ids[0]))
        args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
        others = [fc.request_once(pr.cli[0], 3, 0, new, b"", 2)[0],
                  fc.request_once(pr.cli[0], 2, fc.ACCOUNT, b"\0" * 16, args, 2)[0],
                  fc.request_once(pr.cli[0], 6, 1, b"\0" * 16, struct.pack("<II", 16, 0) + b"e", 2)[0]]
        assert others == [fc.E_STALE] * 3, others
        assert all(w.status is None for w in writes), "node 1 acknowledged alone"
        pr.nodes[0].signal(signal.SIGKILL)
        for x in pr.proxies:
            x.heal()
        pr.rejoin(0)
        for w in writes:
            w.join(60)
        got = [(w.status, fc.balance(pr.cli[1], i)[1] - old[i]) for w, i in zip(writes, ids)]
        assert got == [(fc.OK, 1)] * len(ids), got
        print(f"b1{extra}: node 0 cut off: {refused} reads E_STALE, none answered once node 1 holds newer deposits; "
              "node 1 acknowledges them once node 0 is its standby")
    finally:
        pr.stop()


def b3():
    # The ack timeout (replica-timeout-ms) longer than the lease, so the gap shows.
    pr = th.Pair(proxied=True, extra=("--replica-timeout-ms", "2000"))
    try:
        oid = fc.create_here(pr.to0_cli)
        assert fc.balance(pr.to0_cli, oid)[0] == fc.OK
        # While NOT READY is on record node 0 may serve alone: cut only after READY.
        assert pr.nodes[0].wait_for(r"standby back in sync", 30), pr.nodes[0].text()
        for x in pr.proxies[3:5]:  # node 0 to node 1's replication ports only
            x.cut()
        t0 = time.time()
        seen_stale = None
        while time.time() < t0 + 15:
            st, _ = read(pr.to0_cli, oid)
            if st == fc.E_STALE and seen_stale is None:
                seen_stale = time.time() - t0
            if st == fc.OK and seen_stale is not None:
                break
            time.sleep(0.005)
        assert seen_stale is not None and st == fc.OK, (seen_stale, st)
        assert seen_stale < 1.0, seen_stale
        w = tc.Deposit(pr.cli[0], oid)
        assert not pr.wait_promoted(2), "node 1 promoted while node 0 held NOT READY"
        assert w.status is None, w.status
        for x in pr.proxies[3:5]:
            x.heal()
        w.join(30)
        assert w.status == fc.OK, w.status
        print(f"b3: replication cut: E_STALE after {seen_stale:.2f}s, served again after "
              f"{time.time() - t0:.2f}s under NOT READY on record, not replaced")
    finally:
        pr.stop()


def b5(degrade=False):
    pr = th.Pair()
    try:
        ids = [fc.create_here(pr.cli[0]) for _ in range(8)]
        assert all(fc.deposit(pr.cli[0], i, 7) == fc.OK for i in ids)
        want = {i: fc.balance(pr.cli[0], i)[1] for i in ids}
        said = len(pr.nodes[0].lines)  # a slow start may have been granted already
        pr.nodes[1].signal(signal.SIGTERM)
        pr.nodes[1].p.wait(timeout=30)
        if degrade:
            assert pr.nodes[0].wait_for(r"witness: NOT READY recorded", 30, since=said), pr.nodes[0].text()
        pr.nodes[0].signal(signal.SIGTERM)
        pr.nodes[0].p.wait(timeout=30)
        rounds, both, stop = [0], [], threading.Event()

        def ok(k):
            try:
                return read(pr.cli[k], ids[0])[0] == fc.OK
            except OSError:
                return False

        def sample():
            while not stop.is_set():
                up = [ok(k) for k in (0, 1)]
                rounds[0] += 1
                if all(up):
                    both.append(time.time())

        t = threading.Thread(target=sample)
        t.start()
        try:
            pr.nodes[1] = th.Proc([f"{th.BUILD}/snc_server", "--standby", str(pr.b + 20)] + pr.args[1])
            assert th.wait_port(pr.adm[1], proc=pr.nodes[1]), pr.nodes[1].text()
            time.sleep(th.FAILOVER_MS / 1000 * 3)
            if degrade:
                st = pr.state()
                # NOT READY on record: nothing promotable
                assert st and st[2] == 0 and st[3], (st, pr.nodes[0].text()[-2000:], pr.nodes[1].text()[-2000:])
            pr.nodes[0] = th.Proc([f"{th.BUILD}/snc_server"] + pr.args[0])
            assert th.wait_port(pr.adm[0], proc=pr.nodes[0]), pr.nodes[0].text()
            # Node 1 restarted unproven, so it is not promoted while node 0 is
            # away (AFR-R-56 S2). Node 0 records NOT READY before it proves
            # node 1 (S3), so the READY it left cannot promote node 1 meanwhile.
            t_end, last, since = time.time() + 60, None, time.time()
            while True:
                st = pr.state()
                p = st[2]
                roles = [th.fields(th.ask(pr.adm[k], "HEALTH")[0]).get("role") for k in (0, 1)]
                settled = roles[p] == "p" and roles[1 - p] in ("s", "f") and (p == 1 or not st[3])
                if (st, roles) != last:
                    last, since = (st, roles), time.time()
                if settled and time.time() - since > 2:
                    break
                assert time.time() < t_end, (st, roles, pr.nodes[0].text()[-2000:], pr.nodes[1].text()[-2000:])
                time.sleep(0.1)
        finally:
            stop.set()
            t.join()
        assert p == 0 and st[1] == 0, (st, roles, pr.nodes[0].text()[-2000:])
        assert not both and rounds[0] > 0, (len(both), rounds[0])
        got = {i: fc.balance(pr.cli[p], i)[1] for i in ids}
        assert got == want, (got, want)
        print(f"b5{'d' if degrade else ''}: cutover with node 0 back past failover_ms: node {p} primary at term {st[1]}, "
              f"{rounds[0]} sample rounds, never both answering, balances kept")
    finally:
        pr.stop()


CASES = {"b1": b1, "b1s": lambda: b1(("--shards", "1")), "b3": b3, "b5": b5, "b5d": lambda: b5(True)}

if __name__ == "__main__":
    for name in sys.argv[2:] or CASES:
        CASES[name]()
    print("test_primary_lease: ok")
