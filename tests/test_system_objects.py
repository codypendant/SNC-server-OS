#!/usr/bin/env python3
"""AFR-R-40: system objects (type_id < 256: Session, SlotState) are the
runtime's; no client request may delete them or find them by index.
Real snc_server processes.

  session  A sequenced deposit, then its Session object, found by its
           neighbouring ID (IDs are lease + sequence), is DELETEd: refused
           E_UNKNOWN_OP. A resend of the deposit is replayed, not applied
           again, before and after a SIGKILL and restart. INDEX on the
           session index answers E_BAD_ARGS. An empty account still deletes.
  slot     A slot moved to another group; the system objects next to an
           account minted there afterwards (its SlotState among them) are
           DELETEd: each refused. After the
           destination restarts it still serves the slot. INDEX on the
           slot-state index answers E_BAD_ARGS.

Usage: test_system_objects.py BUILD_DIR [session|slot ...]
"""
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_fail_closed as fc  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
ONLY = sys.argv[2:]
EXEC, DELETE, INDEX = 1, 3, 6
E_TYPE_MISMATCH, E_UNKNOWN_OP, E_BAD_ARGS, E_MIGRATING = 2, 3, 4, 18
SESSION_INDEX, SLOT_INDEX = 0x80000001, 0x80000002
REPLAYED = 4


def req(port, kind, op, target=b"\0" * 16, args=b"", flags=0):
    """(status, response flags, id)."""
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.settimeout(5)
        s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, 1, target, 0) + args)
        buf = b""
        while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf)[0]:
            c = s.recv(65536)
            if not c:
                raise RuntimeError("connection closed")
            buf += c
        _, _, rflags, st = struct.unpack_from("<IBBH", buf)
        return st, rflags, buf[24:40]


def system_neighbours(port, oid, span=64):
    """Objects minted next to oid that exist with a type other than Account."""
    hi, lo = struct.unpack("<QQ", oid)
    ids = (struct.pack("<QQ", hi, q) for q in range(max(1, lo - span), lo + span) if q != lo)
    return [t for t in ids if req(port, EXEC, fc.OP_GET_BALANCE, t)[0] == E_TYPE_MISMATCH]


def refused(port, ids):
    """Each DELETEd under every durability flag: refused."""
    for t in ids:
        for flags in (0, 1, 2):
            assert req(port, DELETE, 0, t, flags=flags)[0] == E_UNKNOWN_OP, (t, flags)


def index(port, index_id, key):
    return req(port, INDEX, index_id, args=struct.pack("<II", 16, 0) + key)[0]


def serving(port, acct):
    try:
        return fc.balance(port, acct)[0] == fc.OK
    except OSError:
        return False


def scenario_session():
    work = tempfile.mkdtemp(prefix="snc-sysobj-")
    port, admin = fc.free_ports(2, span=2)
    args = [f"{BUILD}/snc_server", "--shards", "1", "--objects", "1000", "--data-dir", f"{work}/d",
            "--port", str(port), "--admin-port", str(admin)]
    log = open(f"{work}/log", "a")
    p = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
    try:
        fc.wait(lambda: fc.ask(admin, "PING", 1) is not None, "server up")
        acct = fc.create_here(port)
        oid = fc.oid_bytes(acct)
        cid = 0x5eed
        dep = struct.pack("<QQqQ", cid, 1, 100, 1)
        assert req(port, EXEC, fc.OP_DEPOSIT, oid, dep, flags=4)[0] == fc.OK
        sessions = system_neighbours(port, oid)
        assert len(sessions) == 1, sessions
        assert index(port, SESSION_INDEX, struct.pack("<Q", cid)) == E_BAD_ARGS
        refused(port, sessions)
        st, fl, _ = req(port, EXEC, fc.OP_DEPOSIT, oid, dep, flags=4)
        assert st == fc.OK and fl & REPLAYED, (st, fl)
        assert fc.balance(port, acct) == (fc.OK, 1000100)
        p.kill()
        p.wait()
        p = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
        fc.wait(lambda: serving(port, acct), "restarted")
        st, fl, _ = req(port, EXEC, fc.OP_DEPOSIT, oid, dep, flags=4)
        assert st == fc.OK and fl & REPLAYED, (st, fl)
        assert fc.balance(port, acct) == (fc.OK, 1000100)
        empty = struct.pack("<qQBB6s64s96s", 0, 1, 1, 1, b"", b"e", b"n")
        st, _, eid = req(port, 2, fc.ACCOUNT, args=empty)
        assert st == fc.OK and req(port, DELETE, 0, eid)[0] == fc.OK
        return {"balance": 1000100}
    finally:
        p.kill()
        p.wait()
        shutil.rmtree(work, ignore_errors=True)


def scenario_slot():
    work = tempfile.mkdtemp(prefix="snc-sysobj-")
    c = fc.Cluster(work, groups=2)
    try:
        ids, S = c.create(1, 1, in_slot=4)
        a = fc.owner_primary(c, S)
        b = 3 if a == 1 else 1
        out, err = c.ctl("move", S, c.group_of(b))
        assert out == "DONE", out + err
        assert c.info(b, S)["phase"] == 1  # ACTIVE
        # A sequenced create mints on the shard it reaches, a few IDs after
        # that shard's last: one per shard of B finds S's SlotState (and
        # the new Sessions; every system object found is tried).
        args = struct.pack("<qQBB6s64s96s", 0, 1, 1, 1, b"", b"e", b"n")
        found = []
        for shard in range(2):
            st, _, new = req(c.client[b] + shard, 2, fc.ACCOUNT, args=struct.pack("<QQ", 0x5107 + shard, 1) + args,
                             flags=4)
            assert st == fc.OK, st
            found += system_neighbours(c.client[b], new)
        assert len(found) == 3, found  # two new Sessions and S's SlotState
        assert index(c.client[b], SLOT_INDEX, struct.pack("<H", S)) == E_BAD_ARGS
        refused(c.client[b], found)
        assert c.info(b, S)["phase"] == 1
        c.kill(b)
        c.start(b)
        fc.wait(lambda: c.role(b) in ("p", "n"), "B restarted")
        fc.wait(lambda: c.info(b, S)["serving"] == 1, "S served at B after its restart")
        assert fc.balance(c.client[b], ids[0]) == (fc.OK, 1000000)
        return {"slot": S}
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)


SCEN = {"session": scenario_session, "slot": scenario_slot}


def main():
    for name in ONLY or SCEN:
        t = time.time()
        r = SCEN[name]()
        print(f"{name}: ok {r} ({time.time() - t:.1f}s)", flush=True)
    print("test_system_objects: OK")


if __name__ == "__main__":
    main()
