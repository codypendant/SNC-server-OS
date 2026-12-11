#!/usr/bin/env python3
"""Mint leases from real snc_witness processes (docs/AFR_LEASE_REUSE.md 7.4,
I-1 to I-5): a sync primary and its standby take blocks from three
replicated witnesses (--leases).

  - every start as a primary takes a fresh block, above every earlier one,
    and the IDs it mints are in it;
  - a witness minority down: still a block; a majority down: the start is
    refused, nothing minted;
  - the witnesses restarted on their state: blocks go on above;
  - the standby takes nothing until promoted; its promotion takes a fresh
    block above all;
  - the witnesses replaced by fresh ones (state lost, a lab error): the
    block they give is below one the directory used, and the start is
    refused.

Usage: test_lease_witness.py BUILD_DIR
"""
import os
import re
import shutil
import struct
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
from witness_state import first_start  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
FIRST_BLOCK = 1 << 32


def leases(adm):
    m = re.search(r"leases=(\d+)-(\d+)", af.ask(adm, "STATUS") or "")
    return (int(m[1]), int(m[2])) if m else None


def create(cli):
    args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
    st, _, oid, _ = fc.request(cli, 2, fc.ACCOUNT, b"\0" * 16, args)  # kind 2: CREATE
    assert st == fc.OK, st
    hi, = struct.unpack_from("<Q", oid, 0)
    return hi & ((1 << 56) - 1)  # the lease: the high word's low 56 bits


def main():
    work = tempfile.mkdtemp(prefix="snc-lease-wit-")
    p_cli, s_cli, repl, p_adm, s_adm, *wit = af.free_ports(8)
    peers = ",".join(f"127.0.0.1:{p}" for p in wit)
    common = ["--space-uuid", "b7" * 16, "--objects", "10000", "--shards", "2", "--leases", peers]
    w = [None] * 3
    procs = []

    def start_witness(i):
        w[i] = af.Proc(first_start([f"{BUILD}/snc_witness", "--port", wit[i], "--state", f"{work}/w{i}", "--id", i,
                                    "--peers", peers]))
        procs.append(w[i])

    def stop_witness(i):
        w[i].stop()

    def start(name, args):
        p = af.Proc([str(a) for a in [f"{BUILD}/snc_server", "--data-dir", f"{work}/{name}"] + args + common])
        procs.append(p)
        return p

    def primary():
        return start("p", ["--port", p_cli, "--admin-port", p_adm, "--replica-of", f"127.0.0.1:{repl}",
                           "--replica-timeout-ms", "0"])

    def refused(p, why):
        t_end = time.time() + 30
        while p.p.poll() is None and time.time() < t_end:
            time.sleep(0.05)
        assert p.p.poll() not in (None, 0), "started\n" + p.text()
        assert why in p.text(), p.text()

    try:
        for i in range(3):
            start_witness(i)
        sb = start("s", ["--port", s_cli, "--admin-port", s_adm, "--standby", repl])
        assert af.wait_port(s_adm), sb.text()
        assert leases(s_adm) == (0, 0), "a standby took a block"
        used = []
        for run in range(3):
            if run == 1:
                stop_witness(2)  # a minority down
            pr = primary()
            assert af.wait_port(p_adm) and af.wait_port(p_cli), pr.text()
            lo, hi = leases(p_adm)
            assert lo >= FIRST_BLOCK and all(lo >= h for _, h in used), (lo, hi, used)
            for _ in range(4):
                assert lo <= create(p_cli) < hi
            used.append((lo, hi))
            pr.stop()
        print(f"  three starts as primary, one with a witness down: blocks {used}")

        stop_witness(1)  # a majority down
        refused(primary(), "no mint lease block")
        print("  a witness majority down: the start is refused")

        for i in (1, 2):
            start_witness(i)
        pr = primary()
        assert af.wait_port(p_adm) and af.wait_port(p_cli), pr.text()
        lo, hi = leases(p_adm)
        assert lo >= used[-1][1], (lo, used)
        used.append((lo, hi))
        assert leases(s_adm) == (0, 0)
        pr.stop()
        assert af.ask(s_adm, "PROMOTE") == "OK"
        t_end = time.time() + 30
        while "role=p" not in (af.ask(s_adm, "STATUS") or "") and time.time() < t_end:
            time.sleep(0.05)
        lo, hi = leases(s_adm)
        assert lo >= used[-1][1], (lo, used)
        assert lo <= create(s_cli) < hi
        used.append((lo, hi))
        print(f"  witnesses back on their state: a block above all; the standby's promotion took {lo}-{hi}")

        # The witnesses' state lost and started fresh (against the rules,
        # docs/PAXOS_BALLOTS.md 9): their first block is below one used here.
        sb.stop()
        for i in range(3):
            stop_witness(i)
            os.unlink(f"{work}/w{i}")
            start_witness(i)
        refused(start("s", ["--port", s_cli, "--admin-port", s_adm]), "below one this directory used")
        print("  fresh witnesses: their block is below one used here; the start is refused")
        print("test_lease_witness: ok")
    finally:
        for p in procs:
            p.stop()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
