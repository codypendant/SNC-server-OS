#!/usr/bin/env python3
"""AFR-R-09: a cut-off old primary answers default reads after a new primary
acknowledged newer writes (docs/AFR_PRIMARY_LEASE_DESIGN.md, section 2).

Real processes: tests/test_health.py's sync pair (node 0 primary, node 1
standby, 2 shards each, durable) and three replicated witnesses. Every path
to and from node 0 runs through a proxy, except one direct client port that
stands for a client on node 0's side of the cut.

  1. Create N accounts through node 0 and deposit 1 in each (acknowledged).
  2. Cut every proxy: node 0 reaches neither its standby nor a witness.
  3. Wait until the witnesses promote node 1 and it serves.
  4. Deposit 1000 in each account on node 1 (acknowledged).
  5. Read every balance on node 0 directly, for READ_S seconds.

A read answered OK with the old balance after step 4 acknowledged the new
one is a stale read (violates AFR-G-28); an OK with any other balance is
always a failure. Exits 1 when the outcome differs from EXPECT (stale, or
none), so the same script checks a fix.

Usage: SNC_BUILD=build stale_reads.py [runs] [EXPECT]
"""
import os
import struct
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
os.environ.setdefault("SNC_BUILD", os.path.join(HERE, "..", "..", "build"))
_argv, sys.argv = sys.argv, sys.argv[:1] + [os.environ["SNC_BUILD"]]
import test_health as th  # noqa: E402
sys.argv = _argv

sys.path.insert(0, os.path.join(HERE, "..", "afr_r41_r45"))
import lib  # noqa: E402

N, READ_S = 20, 3.0


def create(port):
    r = lib.call(port, lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(os.urandom(8).hex().encode())))
    assert r["status"] == 0, r
    return r["id"]


E_STALE = 12


def deposit(port, oid, amount):
    # A primary without its lease, or before NOT READY is on record, answers E_STALE.
    t_end = time.time() + 5
    while True:
        r = lib.call(port, lib.frame(lib.EXEC, lib.DEPOSIT, struct.pack("<qQ", amount, 0), target=oid))
        if r["status"] != E_STALE or time.time() > t_end:
            return r["status"]
        time.sleep(0.01)


def read(port, oid):
    r = lib.call(port, lib.frame(lib.EXEC, lib.GET_BALANCE, target=oid), timeout=2)
    return r["status"], (struct.unpack_from("<q", r["body"])[0] if r["status"] == 0 else None)


def one_run():
    pr = th.Pair(proxied=True)
    try:
        ids = [create(pr.to0_cli) for _ in range(N)]
        st = [deposit(pr.to0_cli, i, 1) for i in ids]
        assert all(x == 0 for x in st), st
        old = {i: read(pr.to0_cli, i)[1] for i in ids}
        for x in pr.proxies:
            x.cut()
        t_cut = time.time()
        assert pr.wait_promoted(th.FAILOVER_MS / 1000 + 10), "node 1 never promoted"
        t_prom = time.time() - t_cut
        assert all(deposit(pr.cli[1], i, 1000) == 0 for i in ids), "new primary did not acknowledge"
        new = {i: read(pr.cli[1], i)[1] for i in ids}
        assert all(new[i] == old[i] + 1000 for i in ids), (old, new)
        stale = fresh = refused = other = 0
        statuses = {}
        t_end = time.time() + READ_S
        while time.time() < t_end:
            for i in ids:
                try:
                    st, bal = read(pr.cli[0], i)
                except (OSError, EOFError):
                    refused += 1
                    continue
                statuses[st] = statuses.get(st, 0) + 1
                if st == 0 and bal == old[i]:
                    stale += 1
                elif st == 0 and bal == new[i]:
                    fresh += 1
                elif st != 0:
                    refused += 1
                else:
                    other += 1
        role = th.fields(th.ask(pr.adm[0], "HEALTH", 1)[0]).get("role")
        return dict(promoted_s=round(t_prom, 2), stale=stale, fresh=fresh, refused=refused, other=other,
                    statuses=statuses, old_role=role)
    finally:
        pr.stop()


def main():
    runs = int(sys.argv[1]) if len(sys.argv) > 1 else 3
    expect = sys.argv[2] if len(sys.argv) > 2 else "stale"
    results = [one_run() for _ in range(runs)]
    for k, r in enumerate(results, 1):
        print(f"run {k}: {r}")
    n_stale = sum(1 for r in results if r["stale"] > 0)
    print(f"stale_reads: {n_stale}/{runs} runs answered stale reads after the new primary acknowledged")
    n_other = sum(1 for r in results if r["other"] > 0)
    if n_other:
        print(f"stale_reads: {n_other}/{runs} runs answered OK with neither the old nor the new balance")
    ok = n_other == 0 and (n_stale == runs if expect == "stale" else n_stale == 0)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
