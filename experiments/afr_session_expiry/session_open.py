#!/usr/bin/env python3
"""AFR-R-06 after the fix: session_expiry.py's cases on the OPEN protocol
(docs/AFR_SESSION_EXPIRY.md). A resend in a session the wall clock expired
is refused E_SESSION_EXPIRED, never run again, and no session expires within
one TTL of a start or promotion.

Real processes, C++ snc_server. A preloaded shim (clock_shim.c) adds an
offset to time() for the processes whose command line matches a pattern;
nothing else about the clock changes (leases and the grace use
CLOCK_BOOTTIME).

  step:    one node (lone lease authority, --checkpoint-s 1). A session is
           opened on each shard; sequenced deposit 100 (seq 1), answered OK;
           its resend is replayed. Then the node's time() steps OFFSET s
           forward, WAIT s pass, and the request is resent.
  skew:    a sync pair with three witnesses (tests/test_health.py), every
           node --checkpoint-s 1, node 1's time() OFFSET s ahead of node 0's
           from the start. Sequenced deposit 100 on node 0, answered OK;
           node 0 is SIGKILLed; the witnesses promote node 1; WAIT s later
           the client resends the same request to node 1.
  pending: as skew, but five sequenced deposits (seq 1-5) are sent on one
           connection whose answers are never read before node 0 is killed;
           each is then resent to node 1 with its session and sequence.

TTL_S (optional) sets --session-ttl-s on every node (default 3600). WAIT is
2.5 s (two checkpoints), plus TTL_S when it is under 60, so that the grace
has ended and a checkpoint has run after it. EXPECT:
  replayed  every resend after the clock change is answered from the session
            (pending: seqs 1-4 E_REPLAYED_OLD once seq 5 is held, or a deposit
            the standby never got runs now)
  expired   it is refused E_SESSION_EXPIRED
and in both cases the balance moves by 100 per deposit exactly once. Exits 1
when any run differs.

Usage: SNC_BUILD=build session_open.py step|skew|pending OFFSET_S RUNS EXPECT [TTL_S]
"""
import os
import socket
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

OPEN = 7
REPLAYED_FLAG = 4
E_STANDBY, E_STALE, E_REPLAYED_OLD, E_NOT_OWNER, E_SESSION_EXPIRED = 11, 12, 13, 14, 20


def until_served(f, end_s=10):
    end = time.time() + end_s
    while True:
        r = f()
        if r["status"] not in (E_STANDBY, E_STALE) or time.time() > end:
            return r
        time.sleep(0.05)


def open_sessions(ports):
    """One session per shard (ports in shard order)."""
    out = []
    for p in ports:
        r = until_served(lambda: lib.call(p, lib.frame(OPEN)))
        assert r["status"] == 0, r
        out.append(r["id"])
    return out


def deposit_frame(sid, seq, amount, oid, req_id=1):
    return lib.frame(lib.EXEC, lib.DEPOSIT, struct.pack("<16sQqQ", sid, seq, amount, 0), req_id=req_id,
                     target=oid, flags=lib.SEQ)


def owner_shard(ports, oid):
    for i, p in enumerate(ports):
        r = until_served(lambda: lib.call(p, lib.frame(lib.EXEC, lib.DEPOSIT, struct.pack("<16sQqQ", b"\1" * 16, 1, 0, 0),
                                                       target=oid, flags=lib.SEQ)))
        if r["status"] != E_NOT_OWNER:
            return i
    raise AssertionError("no shard owns the account")


def seq_deposit(ports, shard, sids, oid, seq, amount):
    r = until_served(lambda: lib.call(ports[shard], deposit_frame(sids[shard], seq, amount, oid)))
    return r["status"], bool(r["flags"] & REPLAYED_FLAG)


def balance(ports, oid):
    for p in ports:
        r = lib.call(p, lib.frame(lib.EXEC, lib.GET_BALANCE, target=oid))
        if r["status"] == 0:
            return struct.unpack_from("<q", r["body"])[0]
    return None


def create(ports):
    for p in ports:
        r = until_served(lambda: lib.call(p, lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(b"r06"))))
        if r["status"] == 0:
            return r["id"]
    raise AssertionError(r)


def wait_s(ttl):
    return 2.5 + (ttl if ttl < 60 else 0)


def run_step(skew, offset, ttl):
    d = lib.work_dir("r06-step")
    os.rename(d, d.replace("snc-r41-", "snc-"))
    d = d.replace("snc-r41-", "snc-")
    lp, port, adm = lib.free_ports(3)
    la, auth = lib.authority(d, lp)
    open(skew, "w").close()
    srv = lib.server(d, "n", port, adm, ["--leases", f"127.0.0.1:{lp}", "--lease-authority", auth,
                                          "--checkpoint-s", "1", "--session-ttl-s", str(ttl)])
    try:
        ports = [port]
        oid = create(ports)
        sh = owner_shard(ports, oid)
        sids = open_sessions(ports)
        b0 = balance(ports, oid)
        first = seq_deposit(ports, sh, sids, oid, 1, 100)
        again = seq_deposit(ports, sh, sids, oid, 1, 100)
        with open(skew, "w") as f:
            f.write(f"{d}/n {offset}\n")
        time.sleep(wait_s(ttl))
        late = [seq_deposit(ports, sh, sids, oid, 1, 100)]
        return b0, balance(ports, oid), first, again, late
    finally:
        srv.stop()
        la.stop()
        lib.shutil.rmtree(d, ignore_errors=True)


def run_pair(skew, offset, ttl, pending):
    sys.argv = sys.argv[:1] + [BUILD]
    sys.path.insert(0, os.path.join(ROOT, "tests"))
    import test_health as th
    with open(skew, "w") as f:
        f.write(f"/n1 {offset}\n")
    pr = th.Pair(extra=["--checkpoint-s", "1", "--session-ttl-s", str(ttl)])
    try:
        p0 = [pr.cli[0], pr.cli[0] + 1]
        p1 = [pr.cli[1], pr.cli[1] + 1]
        oid = create(p0)
        sh = owner_shard(p0, oid)
        sids = open_sessions(p0)
        b0 = balance(p0, oid)
        if pending:
            # Sent on one connection; the answers are never read.
            s = socket.create_connection(("127.0.0.1", p0[sh]), 5)
            s.sendall(b"".join(deposit_frame(sids[sh], q, 100, oid, req_id=q) for q in range(1, 6)))
            time.sleep(0.3)
            first = again = (None, None)
        else:
            first = seq_deposit(p0, sh, sids, oid, 1, 100)
            again = seq_deposit(p0, sh, sids, oid, 1, 100)
        pr.nodes[0].p.kill()
        assert pr.wait_promoted(th.FAILOVER_MS / 1000 + 20), "node 1 never promoted"
        if pending:
            s.close()
        time.sleep(wait_s(ttl))
        late = [seq_deposit(p1, sh, sids, oid, q, 100) for q in (range(1, 6) if pending else (1,))]
        return b0, balance(p1, oid), first, again, late
    finally:
        pr.stop()


def main():
    mode, offset, runs, expect = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    ttl = int(sys.argv[5]) if len(sys.argv) > 5 else 3600
    skew = f"/tmp/snc-session-expiry-skew-{os.getpid()}"
    os.environ["SNC_SKEW_FILE"] = skew
    os.environ["LD_PRELOAD"] = SHIM
    bad = 0
    try:
        for i in range(runs):
            if mode == "step":
                b0, b1, first, again, late = run_step(skew, offset, ttl)
            else:
                b0, b1, first, again, late = run_pair(skew, offset, ttl, mode == "pending")
            n = len(late)
            if expect == "expired":
                ok_late = all(x == (E_SESSION_EXPIRED, False) for x in late)
            else:  # pending: an older seq is E_REPLAYED_OLD; one the standby never got runs now
                ok_late = all((x[0] == 0 and (x[1] or mode == "pending")) or (x[0] == E_REPLAYED_OLD and x[1] and mode == "pending")
                              for x in late)
            moved = b1 - b0
            ok = ok_late and moved == 100 * n
            print(f"run {i + 1} {mode} offset {offset}s ttl {ttl}s: first (status {first[0]}, replayed {first[1]}), "
                  f"resend before (status {again[0]}, replayed {again[1]}), "
                  f"resends after {[(st, rp) for st, rp in late]}; balance {b0} -> {b1} "
                  f"({moved // 100} of {n} deposits applied): {'as expected' if ok else 'UNEXPECTED'}", flush=True)
            bad += not ok
    finally:
        os.environ.pop("LD_PRELOAD")
        for f in (skew, SHIM):
            if os.path.exists(f):
                os.unlink(f)
    print(f"{runs - bad} of {runs} runs {expect}, each deposit applied once")
    sys.exit(1 if bad else 0)


main()
