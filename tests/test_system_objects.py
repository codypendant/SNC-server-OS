#!/usr/bin/env python3
"""AFR-R-40: system objects (type_id < 256: Session, SlotState) are the
runtime's; no client request may delete them or find them by index.
Real snc_server processes.

  session  A sequenced deposit, then its Session object, also found by its
           neighbouring ID (IDs are lease + sequence), is DELETEd: refused
           E_UNKNOWN_OP. A resend of the deposit is replayed, not applied
           again, before and after a SIGKILL and restart. INDEX on the
           session index answers E_BAD_ARGS; a client CREATE of a system type
           answers E_UNKNOWN_OP. An empty account still deletes.
  slot     A slot moved to another group; the system objects next to an
           account minted there afterwards (its SlotState among them) are
           DELETEd: each refused. After the destination restarts it still
           serves the slot. INDEX on the slot-state index answers E_BAD_ARGS.
  failover A sync pair: the client's Session DELETE is refused at the
           primary, which is SIGKILLed; the resend to the promoted standby is
           replayed, not applied again.
  sealed   A move stopped after STAGED: the source's SEALED SlotState
           DELETE is refused; after the source restarts it stays sealed
           (a write there is E_MIGRATING) and the move finishes DONE with
           the destination holding the balance from before the move.

Usage: test_system_objects.py BUILD_DIR [session|slot|failover|sealed ...]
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
import witness_state  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
ONLY = sys.argv[2:]
EXEC, DELETE, INDEX, OPEN = 1, 3, 6, 7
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


def open_session(port):
    st, _, sid = req(port, OPEN, 0)
    assert st == fc.OK, st
    return sid


def seq_create(port):
    """An account minted by the shard at port (a sequenced create runs where
    it is sent), seq 1 of a session opened there; its ID and the session."""
    sid = open_session(port)
    args = struct.pack("<qQBB6s64s96s", 1000000, 1, 1, 1, b"", b"e", b"n")
    st, _, oid = req(port, 2, fc.ACCOUNT, args=struct.pack("<16sQ", sid, 1) + args, flags=4)
    assert st == fc.OK, st
    return oid, sid


def until(f, timeout=30):
    """f() until it answers other than overloaded, shutting down, standby,
    stale, no map yet or fenced."""
    end = time.time() + timeout
    while True:
        try:
            r = f()
        except OSError:
            r = None
        if (r is not None and r[0] not in (9, 10, 11, 12, 15, 17)) or time.time() > end:
            return r
        time.sleep(0.1)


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
    auth = witness_state.Authority(BUILD, work)
    args = [f"{BUILD}/snc_server", "--shards", "1", "--objects", "1000", "--data-dir", f"{work}/d",
            "--port", str(port), "--admin-port", str(admin)] + auth.args
    log = open(f"{work}/log", "a")
    p = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
    try:
        fc.wait(lambda: fc.ask(admin, "PING", 1) is not None, "server up")
        acct = fc.create_here(port)
        oid = fc.oid_bytes(acct)
        sid = open_session(port)
        dep = struct.pack("<16sQqQ", sid, 1, 100, 1)
        assert req(port, EXEC, fc.OP_DEPOSIT, oid, dep, flags=4)[0] == fc.OK
        sessions = system_neighbours(port, oid)
        assert sessions == [sid], sessions
        assert index(port, SESSION_INDEX, struct.pack("<Q", 0x5eed)) == E_BAD_ARGS
        refused(port, sessions)
        assert [req(port, 2, t)[0] for t in (1, 2)] == [E_UNKNOWN_OP] * 2  # client CREATE of a system type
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
        auth.stop()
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
        found = [t for shard in range(2)
                 for t in system_neighbours(c.client[b], seq_create(c.client[b] + shard)[0])]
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


def scenario_failover():
    work = tempfile.mkdtemp(prefix="snc-sysobj-")
    c = fc.Cluster(work, groups=1, async_replica=False)
    try:
        oid, sid = seq_create(c.client[1])
        acct = "%016x%016x" % struct.unpack("<QQ", oid)
        dep = struct.pack("<16sQqQ", sid, 2, 100, 1)
        assert req(c.client[1], EXEC, fc.OP_DEPOSIT, oid, dep, flags=4)[0] == fc.OK
        sessions = system_neighbours(c.client[1], oid)
        assert len(sessions) == 1, sessions
        refused(c.client[1], sessions)
        c.kill(1)
        c.promote(2)
        st, fl, _ = until(lambda: req(c.client[2], EXEC, fc.OP_DEPOSIT, oid, dep, flags=4))
        assert st == fc.OK and fl & REPLAYED, (st, fl)
        assert fc.balance(c.client[2], acct) == (fc.OK, 1000100)
        return {"balance": 1000100}
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)


def scenario_sealed():
    work = tempfile.mkdtemp(prefix="snc-sysobj-")
    c = fc.Cluster(work, groups=2, async_replica=False)
    try:
        ids, S = c.create(1, 1, in_slot=4)
        a = fc.owner_primary(c, S)
        b = 3 if a == 1 else 1
        _, bal0 = fc.balance(c.client[a], ids[0])
        out, err = c.ctl("move", "--stop-after", "staged", S, c.group_of(b))
        assert out == "STOPPED staged", out + err
        assert c.info(a, S)["phase"] == 2  # SEALED
        # Minted after the seal on each of A's shards: S's SlotState and the
        # two new Sessions.
        found = [t for shard in range(2)
                 for t in system_neighbours(c.client[a], seq_create(c.client[a] + shard)[0])]
        assert len(found) == 3, found
        refused(c.client[a], found)
        c.kill(a)
        c.start(a)
        fc.wait(lambda: c.role(a) in ("p", "n"), "A restarted")
        i = c.info(a, S)
        assert i["phase"] == 2 and i["serving"] == 0, i
        assert until(lambda: (fc.deposit(c.client[a], ids[0], 777),))[0] == E_MIGRATING
        out, err = c.ctl("move", S, c.group_of(b))
        assert out == "DONE", out + err
        assert fc.balance(c.client[b], ids[0]) == (fc.OK, bal0)
        return {"slot": S}
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)


SCEN = {"session": scenario_session, "slot": scenario_slot, "failover": scenario_failover, "sealed": scenario_sealed}


def main():
    for name in ONLY or SCEN:
        t = time.time()
        r = SCEN[name]()
        print(f"{name}: ok {r} ({time.time() - t:.1f}s)", flush=True)
    print("test_system_objects: OK")


if __name__ == "__main__":
    main()
