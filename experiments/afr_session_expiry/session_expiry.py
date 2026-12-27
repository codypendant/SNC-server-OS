#!/usr/bin/env python3
"""AFR-R-06: a sequenced request that was applied runs a second time once its
session has been expired by the wall clock (docs/AFR_SESSION_EXPIRY.md).

Real processes, C++ snc_server. A preloaded shim (clock_shim.c) adds an
offset to time() for the processes whose command line matches a pattern;
nothing else about the clock changes (leases use CLOCK_BOOTTIME).

  step: one node (lone lease authority, --checkpoint-s 1). Sequenced deposit
        100 (client 77, seq 1), answered OK; its resend is replayed. Then the
        node's time() steps 7200 s forward (more than the 3600 s TTL), two
        checkpoints pass, and the same request is resent.
  skew: a sync pair with three witnesses (tests/test_health.py), every node
        --checkpoint-s 1, node 1's time() 7200 s ahead of node 0's from the
        start. Sequenced deposit 100 on node 0, answered OK; node 0 is
        SIGKILLed; the witnesses promote node 1; the client resends the same
        request to node 1, as net::Client does after a failover.

offset 0 runs the same steps as a control. Correct behaviour: the resend is
replayed (or refused) and the balance moves by 100 once. Exits 1 when the
outcome differs from EXPECT (double or once).

Usage: SNC_BUILD=build session_expiry.py step|skew OFFSET_S RUNS EXPECT
"""
import os
import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "..", "..")
os.environ.setdefault("SNC_BUILD", os.path.join(ROOT, "build"))
BUILD = os.environ["SNC_BUILD"]
SHIM = "/tmp/snc-session-expiry-shim.so"
subprocess.run(["gcc", "-O2", "-shared", "-fPIC", "-o", SHIM, os.path.join(HERE, "clock_shim.c")], check=True)

sys.path.insert(0, os.path.join(ROOT, "experiments", "afr_r41_r45"))
import lib  # noqa: E402

REPLAYED_FLAG = 4
E_STANDBY, E_STALE, E_NOT_OWNER = 11, 12, 14


def seq_deposit(ports, oid, cid, seq, amount):
    body = struct.pack("<QQ", cid, seq) + struct.pack("<qQ", amount, 0)
    end = time.time() + 10
    while True:
        for p in ports:
            r = lib.call(p, lib.frame(lib.EXEC, lib.DEPOSIT, body, target=oid, flags=lib.SEQ))
            if r["status"] != E_NOT_OWNER:
                break
        if r["status"] not in (E_STANDBY, E_STALE) or time.time() > end:
            return p, r["status"], bool(r["flags"] & REPLAYED_FLAG)
        time.sleep(0.05)


def balance(ports, oid):
    for p in ports:
        r = lib.call(p, lib.frame(lib.EXEC, lib.GET_BALANCE, target=oid))
        if r["status"] == 0:
            return struct.unpack_from("<q", r["body"])[0]
    return None


def run_step(skew, offset):
    d = lib.work_dir("r06-step")
    os.rename(d, d.replace("snc-r41-", "snc-"))
    d = d.replace("snc-r41-", "snc-")
    lp, port, adm = lib.free_ports(3)
    la, auth = lib.authority(d, lp)
    open(skew, "w").close()
    srv = lib.server(d, "n", port, adm, ["--leases", f"127.0.0.1:{lp}", "--lease-authority", auth,
                                          "--checkpoint-s", "1"])
    try:
        oid = lib.call(port, lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(b"r06")))["id"]
        b0 = balance([port], oid)
        first = seq_deposit([port], oid, 77, 1, 100)
        again = seq_deposit([port], oid, 77, 1, 100)
        with open(skew, "w") as f:
            f.write(f"{d}/n {offset}\n")
        time.sleep(2.5)
        late = seq_deposit([port], oid, 77, 1, 100)
        b1 = balance([port], oid)
        return b0, b1, first, again, late
    finally:
        srv.stop()
        la.stop()
        lib.shutil.rmtree(d, ignore_errors=True)


def run_skew(skew, offset):
    sys.argv = sys.argv[:1] + [BUILD]
    sys.path.insert(0, os.path.join(ROOT, "tests"))
    import test_health as th
    with open(skew, "w") as f:
        f.write(f"/n1 {offset}\n")
    pr = th.Pair(extra=["--checkpoint-s", "1"])
    try:
        p0 = [pr.cli[0], pr.cli[0] + 1]
        p1 = [pr.cli[1], pr.cli[1] + 1]
        oid = None
        for p in p0:
            r = lib.call(p, lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(b"r06")))
            if r["status"] == 0:
                oid = r["id"]
                break
        assert oid, r
        b0 = balance(p0, oid)
        first = seq_deposit(p0, oid, 77, 1, 100)
        again = seq_deposit(p0, oid, 77, 1, 100)
        pr.nodes[0].p.kill()
        assert pr.wait_promoted(th.FAILOVER_MS / 1000 + 20), "node 1 never promoted"
        time.sleep(2.5)
        late = seq_deposit(p1, oid, 77, 1, 100)
        b1 = balance(p1, oid)
        return b0, b1, first, again, late
    finally:
        pr.stop()


def main():
    mode, offset, runs, expect = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    skew = f"/tmp/snc-session-expiry-skew-{os.getpid()}"
    os.environ["SNC_SKEW_FILE"] = skew
    os.environ["LD_PRELOAD"] = SHIM
    bad = 0
    try:
        for i in range(runs):
            b0, b1, first, again, late = (run_step if mode == "step" else run_skew)(skew, offset)
            got = "double" if b1 - b0 == 200 else "once" if b1 - b0 == 100 else f"moved {b1 - b0}"
            print(f"run {i + 1} {mode} offset {offset}s: first (status {first[1]}, replayed {first[2]}), "
                  f"resend before (status {again[1]}, replayed {again[2]}), "
                  f"resend after (status {late[1]}, replayed {late[2]}); balance {b0} -> {b1}: {got}", flush=True)
            bad += got != expect
    finally:
        os.environ.pop("LD_PRELOAD")
        for f in (skew, SHIM):
            if os.path.exists(f):
                os.unlink(f)
    print(f"{runs - bad} of {runs} runs {expect}")
    sys.exit(1 if bad else 0)


main()
