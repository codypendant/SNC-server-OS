#!/usr/bin/env python3
"""Primary lease with real processes (docs/AFR_PRIMARY_LEASE_DESIGN.md):
b1  node 0 cut off from everything: once node 1 is promoted and has
    acknowledged a deposit, node 0 answers no read with the old balance (B1);
b3  only the replication link cut: node 0 answers E_STALE once its lease
    ends, then serves again once the witnesses grant DEGRADE (A2), and is
    not replaced (B3)."""
import sys
import time

import test_fail_closed as fc
import test_health as th

READ_S = 2.0


def read(port, oid):
    st, _, _, body = fc.request_once(port, 1, fc.OP_GET_BALANCE, fc.oid_bytes(oid), b"", 2)
    return st, (int.from_bytes(body[:8], "little", signed=True) if st == fc.OK else None)


def b1():
    pr = th.Pair(proxied=True)
    try:
        ids = [fc.create_here(pr.to0_cli) for _ in range(8)]
        old = {i: fc.balance(pr.to0_cli, i)[1] for i in ids}
        assert pr.nodes[0].wait_for(r"standby back in sync", 30), pr.nodes[0].text()
        for x in pr.proxies:
            x.cut()
        assert pr.wait_promoted(th.FAILOVER_MS / 1000 + 10), "node 1 never promoted"
        assert all(fc.deposit(pr.cli[1], i, 1000) == fc.OK for i in ids), "node 1 did not acknowledge"
        stale = refused = 0
        t_end = time.time() + READ_S
        while time.time() < t_end:
            for i in ids:
                st, bal = read(pr.cli[0], i)
                stale += st == fc.OK and bal == old[i]
                refused += st == fc.E_STALE
        assert stale == 0 and refused > 0, (stale, refused)
        print(f"b1: node 0 cut off: {refused} reads E_STALE, none stale after node 1 acknowledged")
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
        assert fc.deposit(pr.to0_cli, oid, 5) == fc.OK
        assert not pr.wait_promoted(1), "node 1 promoted while node 0 held NOT READY"
        print(f"b3: replication cut: E_STALE after {seen_stale:.2f}s, served again after "
              f"{time.time() - t0:.2f}s under NOT READY on record, not replaced")
    finally:
        pr.stop()


CASES = {"b1": b1, "b3": b3}

if __name__ == "__main__":
    for name in sys.argv[2:] or CASES:
        CASES[name]()
    print("test_primary_lease: ok")
