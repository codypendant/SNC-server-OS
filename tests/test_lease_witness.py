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
  - the authority keeps one identity across witness restarts; its state
    rolled back to an older copy keeps the identity, and only the block
    below one the directory used refuses the start (an identity does not
    detect rollback);
  - the witnesses replaced by fresh ones (state lost, a lab error): a new
    identity, and the start is refused;
  - a two-group static cluster: a node naming no authority, or given
    blocks by another lone authority than the one named, is refused
    (docs/AFR_LEASE_REUSE.md 7.7).

Usage: test_lease_witness.py BUILD_DIR
"""
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
from witness_state import authority_id, first_start, lease_authority  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
FIRST_BLOCK = 1 << 32


def leases(adm):
    m = re.search(r"leases=(\d+)-(\d+)", af.ask(adm, "STATUS") or "")
    return (int(m[1]), int(m[2])) if m else None


def create_id(cli):
    args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
    st, _, oid, _ = fc.request(cli, 2, fc.ACCOUNT, b"\0" * 16, args)
    assert st == fc.OK, st
    return bytes(oid)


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
    common = ["--objects", "10000", "--shards", "2", "--leases", peers]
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
        ident = authority_id(BUILD, wit[0])
        common += ["--lease-authority", ident]
        used = []
        for run in range(3):
            if run == 1:
                stop_witness(2)  # a minority down
            pr = primary()
            assert af.wait_port(p_adm) and af.wait_port(p_cli), pr.text()
            if run == 0:  # the standby joins the space the primary founded (N1)
                uuid = re.search(r"uuid=(\w+)", af.ask(p_adm, "HEALTH") or "").group(1)
                sb = start("s", ["--port", s_cli, "--admin-port", s_adm, "--standby", repl, "--space-uuid", uuid])
                assert af.wait_port(s_adm), sb.text()
                assert leases(s_adm) == (0, 0), "a standby took a block"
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

        stop_witness(0)
        for i in range(3):
            shutil.copy(f"{work}/w{i}", f"{work}/w{i}.old")
            start_witness(i)
        assert authority_id(BUILD, wit[1]) == ident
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

        # Rolled back to the older copies (against the rules,
        # docs/PAXOS_BALLOTS.md 9): the same identity, a block below.
        sb.stop()
        for i in range(3):
            stop_witness(i)
            shutil.copy(f"{work}/w{i}.old", f"{work}/w{i}")
            start_witness(i)
        assert authority_id(BUILD, wit[2]) == ident
        refused(start("s", ["--port", s_cli, "--admin-port", s_adm]), "below one this directory used")
        print(f"  witnesses rolled back: identity {ident} unchanged; the block below one used here refuses the start")

        # The witnesses' state lost and started fresh: another identity.
        for i in range(3):
            stop_witness(i)
            os.unlink(f"{work}/w{i}")
            start_witness(i)
        assert authority_id(BUILD, wit[0]) != ident
        refused(start("s", ["--port", s_cli, "--admin-port", s_adm]), "not the one this cluster names")
        common[-1] = authority_id(BUILD, wit[0])
        refused(start("s", ["--port", s_cli, "--admin-port", s_adm]), "not the one this directory took blocks from")
        print("  fresh witnesses: another identity; the start is refused, named or not by the configuration")
        two_lone_authorities(work, procs)
        print("test_lease_witness: ok")
    finally:
        for p in procs:
            p.stop()
        shutil.rmtree(work, ignore_errors=True)


def two_lone_authorities(work, procs):
    """L1-D: two groups, two lone authorities that both start at 2^32."""
    l0, l1, c0, c1, wa, wb = af.free_ports(6)
    for port, name in ((wa, "la"), (wb, "lb")):
        procs.append(af.Proc(lease_authority(BUILD, str(port), f"{work}/{name}")))
    ida, idb = authority_id(BUILD, wa), authority_id(BUILD, wb)
    assert ida != idb, ida
    cluster = f"127.0.0.1:{l0}:1:{c0},127.0.0.1:{l1}:1:{c1}"

    def node(group, port, leases, named):
        args = [f"{BUILD}/snc_server", "--shards", 1, "--objects", 1000, "--port", port, "--cluster", cluster,
                "--group", group, "--member", 0, "--links-generation-file", f"{work}/gen{group}",
                "--leases", f"127.0.0.1:{leases}"] + (["--lease-authority", named] if named else [])
        p = af.Proc([str(a) for a in args])
        procs.append(p)
        return p

    def refused(p, why):
        t_end = time.time() + 30
        while p.p.poll() is None and time.time() < t_end:
            time.sleep(0.05)
        assert p.p.poll() not in (None, 0), "started\n" + p.text()
        assert why in p.text(), p.text()

    for bad in ("0", "-1", "1ffffffffffffffff", "0x1a", " 1a"):
        r = subprocess.run([f"{BUILD}/snc_server", "--lease-authority", bad], capture_output=True, text=True, timeout=10)
        assert r.returncode == 2 and "--lease-authority" in r.stderr, (bad, r.returncode, r.stderr)
    a = node(0, c0, wa, ida)
    assert af.wait_port(c0), a.text()
    refused(node(1, c1, wb, ida), "not the one this cluster names")
    refused(node(1, c1, wb, None), "needs a lease authority")
    b = node(1, c1, wa, ida)
    assert af.wait_port(c1), b.text()
    print("  two lone authorities: group 1 on the other one, or naming none, refused; on the named one it starts")

    # L1-E: one async pair. The primary on A acknowledges creates its standby
    # never receives; the standby must name A and have met a primary naming it.
    p_cli, p_adm, s_cli, s_adm, repl = af.free_ports(5)
    common = ["--objects", "10000", "--shards", "2"]

    def member(name, args):
        p = af.Proc([str(a) for a in [f"{BUILD}/snc_server", "--data-dir", f"{work}/pair-{name}"] + args + common])
        procs.append(p)
        return p
    pr = member("p", ["--port", p_cli, "--admin-port", p_adm, "--replica-of", f"127.0.0.1:{repl}",
                      "--async-replica", "--accept-acked-write-loss", "--leases", f"127.0.0.1:{wa}", "--lease-authority", ida])
    assert af.wait_port(p_cli), pr.text()
    acked = {create_id(p_cli) for _ in range(8)}
    uuid = re.search(r"uuid=(\w+)", af.ask(p_adm, "HEALTH") or "").group(1)  # standbys join its space (N1)
    pr.stop()
    standby = ["--port", s_cli, "--admin-port", s_adm, "--standby", repl, "--leases", f"127.0.0.1:{wb}",
               "--space-uuid", uuid]
    refused(member("s0", standby), "needs a lease authority")
    sdir = f"{work}/pair-s"

    def promote_refused(proc, why):
        assert af.wait_port(s_adm), proc.text()
        assert af.ask(s_adm, "PROMOTE") == "OK"
        t_end = time.time() + 30
        while f"promote refused: {why}" not in proc.text() and time.time() < t_end:
            time.sleep(0.05)
        assert f"promote refused: {why}" in proc.text(), proc.text()
        assert "role=s" in (af.ask(s_adm, "STATUS") or ""), af.ask(s_adm, "STATUS")
        proc.stop()

    def primary():
        return member("p", ["--port", p_cli, "--admin-port", p_adm, "--replica-of", f"127.0.0.1:{repl}",
                            "--async-replica", "--accept-acked-write-loss", "--leases", f"127.0.0.1:{wa}", "--lease-authority", ida])
    unverified = "promote: this standby never verified its lease authority with a primary"
    # Never met a primary, naming B or A: not promoted; its directory does not start as a primary.
    for named, leases in ((idb, wb), (ida, wa)):
        shutil.rmtree(sdir, ignore_errors=True)
        s = ["--port", s_cli, "--admin-port", s_adm, "--standby", repl, "--space-uuid", uuid,
             "--leases", f"127.0.0.1:{leases}", "--lease-authority", named]
        promote_refused(member("s", s), unverified)
        refused(member("s", ["--port", s_cli, "--admin-port", s_adm,
                             "--leases", f"127.0.0.1:{leases}", "--lease-authority", named]),
                "never verified its lease authority with a primary")
    # Met the primary on A naming B: the handshake is refused, nothing verified.
    shutil.rmtree(sdir, ignore_errors=True)
    sb = member("s", ["--port", s_cli, "--admin-port", s_adm, "--standby", repl, "--space-uuid", uuid,
                      "--leases", f"127.0.0.1:{wb}", "--lease-authority", idb])
    assert af.wait_port(s_adm), sb.text()
    pr = primary()
    t_end = time.time() + 30
    while "names another lease authority" not in sb.text() and time.time() < t_end:
        time.sleep(0.05)
    assert "names another lease authority" in sb.text(), sb.text()
    pr.stop()
    assert not os.path.exists(f"{sdir}/lease_authority")
    promote_refused(sb, unverified)
    # Naming A: verified by the handshake; down while the primary acknowledges
    # more; promoted on A, it issues none of them.
    shutil.rmtree(sdir, ignore_errors=True)
    s = ["--port", s_cli, "--admin-port", s_adm, "--standby", repl, "--space-uuid", uuid,
         "--leases", f"127.0.0.1:{wa}", "--lease-authority", ida]
    sb = member("s", s)
    assert af.wait_port(s_adm), sb.text()
    pr = primary()
    t_end = time.time() + 30
    while not os.path.exists(f"{sdir}/lease_authority") and time.time() < t_end:
        time.sleep(0.05)
    assert os.path.exists(f"{sdir}/lease_authority"), sb.text()
    sb.stop()
    assert af.wait_port(p_cli), pr.text()
    acked |= {create_id(p_cli) for _ in range(8)}
    pr.stop()
    sb = member("s", s)
    assert af.wait_port(s_adm), sb.text()
    assert af.ask(s_adm, "PROMOTE") == "OK"
    t_end = time.time() + 30
    while "role=p" not in (af.ask(s_adm, "STATUS") or "") and time.time() < t_end:
        time.sleep(0.05)
    assert not acked & {create_id(s_cli) for _ in range(8)}
    print("  async pair: a standby naming none refused; unverified (never met, or met a primary naming another) not promoted; verified on A, no acked ID again")


if __name__ == "__main__":
    main()
