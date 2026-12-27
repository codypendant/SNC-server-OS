#!/usr/bin/env python3
"""AFR-R-06, upgrade: a session made before OPEN (client_id != 0) is never
matched after the upgrade, even by its ObjectID (docs/AFR_SESSION_EXPIRY.md
section 9, Codex item 2).

Real processes, one node with a lone lease authority. The old snc_server
(SNC_OLD_BUILD, from before the fix) applies a sequenced deposit 100 as
client 77 seq 1 and stops; its Session object is found by its neighbouring
ID (IDs are lease + sequence). The new snc_server (SNC_BUILD) starts on the
same directory. Sequenced deposits naming that ObjectID, seq 1 (the applied
one) and seq 2 (new), must both be refused E_SESSION_EXPIRED with the
balance unchanged; a session opened now then deposits once.

Usage: SNC_BUILD=build SNC_OLD_BUILD=OLD_BUILD legacy_session.py RUNS
"""
import os
import struct
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "..", "..")
os.environ.setdefault("SNC_BUILD", os.path.join(ROOT, "build"))
NEW, OLD = os.environ["SNC_BUILD"], os.environ["SNC_OLD_BUILD"]

sys.path.insert(0, os.path.join(ROOT, "experiments", "afr_r41_r45"))
import lib  # noqa: E402

OPEN, E_TYPE_MISMATCH, E_SESSION_EXPIRED = 7, 2, 20


def served(f, end_s=20):
    end = time.time() + end_s
    while True:
        try:
            r = f()
            if r["status"] not in (11, 12) or time.time() > end:
                return r
        except OSError:
            if time.time() > end:
                raise
        time.sleep(0.1)


def run():
    d = lib.work_dir("r06-legacy")
    lp, port, adm = lib.free_ports(3)
    la, auth = lib.authority(d, lp)
    args = ["--leases", f"127.0.0.1:{lp}", "--lease-authority", auth]
    try:
        lib.BUILD = OLD
        srv = lib.server(d, "n", port, adm, args)
        try:
            oid = served(lambda: lib.call(port, lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(b"legacy"))))["id"]
            body = struct.pack("<QQqQ", 77, 1, 100, 0)
            old = lib.call(port, lib.frame(lib.EXEC, lib.DEPOSIT, body, target=oid, flags=lib.SEQ))["status"]
            hi, lo = struct.unpack("<QQ", oid)
            near = [struct.pack("<QQ", hi, q) for q in range(max(1, lo - 64), lo + 64) if q != lo]
            legacy = [t for t in near if lib.call(port, lib.frame(lib.EXEC, lib.GET_BALANCE, target=t))["status"]
                      == E_TYPE_MISMATCH]
        finally:
            srv.stop()
        assert old == 0 and len(legacy) == 1, (old, legacy)
        lib.BUILD = NEW
        srv = lib.server(d, "n", port, adm, args)
        try:
            b0 = served(lambda: lib.call(port, lib.frame(lib.EXEC, lib.GET_BALANCE, target=oid)))
            b0 = struct.unpack_from("<q", b0["body"])[0]
            late = []
            for seq in (1, 2):
                r = lib.call(port, lib.frame(lib.EXEC, lib.DEPOSIT, struct.pack("<16sQqQ", legacy[0], seq, 100, 0),
                                             target=oid, flags=lib.SEQ))
                late.append((r["status"], bool(r["flags"] & 4)))
            b1 = lib.balance(port, oid)
            sid = lib.call(port, lib.frame(OPEN))["id"]
            fresh = lib.call(port, lib.frame(lib.EXEC, lib.DEPOSIT, struct.pack("<16sQqQ", sid, 1, 100, 0), target=oid,
                                             flags=lib.SEQ))["status"]
            b2 = lib.balance(port, oid)
        finally:
            srv.stop()
        return b0, late, b1, fresh, b2
    finally:
        la.stop()
        lib.shutil.rmtree(d, ignore_errors=True)


def main():
    runs = int(sys.argv[1])
    bad = 0
    for i in range(runs):
        b0, late, b1, fresh, b2 = run()
        ok = late == [(E_SESSION_EXPIRED, False)] * 2 and b1 == b0 and fresh == 0 and b2 == b0 + 100
        print(f"run {i + 1}: old build applied client 77 seq 1 (balance {b0}); new build, legacy session's ID "
              f"seq 1, seq 2: {late}, balance {b1}; new session seq 1: status {fresh}, balance {b2}: "
              f"{'as expected' if ok else 'UNEXPECTED'}", flush=True)
        bad += not ok
    print(f"{runs - bad} of {runs} runs: the legacy session is never matched")
    sys.exit(1 if bad else 0)


main()
