#!/usr/bin/env python3
"""O-1 of docs/AFR_BACKUP_RESTORE.md: the declared restore (section 4.2) on a witness-HA pair
(tests/test_health.py Pair: two nodes, two shards, three witnesses that are also the lease authority).

  H1  no failover since the copy: both stopped, n0's copy put back, history deleted, n1 cleared;
      n0 started with its first-start command, n1 seeded from it.
  H2  a failover since the copy: n0 killed, n1 promoted by the witnesses (term 1) and written to,
      then stopped; n0's copy (term 0) put back the same way and started.

Exit 0 when both match the outcomes recorded in the design doc; 1 (AssertionError) otherwise.
Usage: ha_restore.py BUILD_DIR
"""
import os
import shutil
import signal
import struct
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
import test_health as th  # noqa: E402
import test_fail_closed as fc  # noqa: E402

BUILD = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "build")
th.BUILD = BUILD
ARGS = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")


def create(port):
    st, _, oid, _ = fc.request(port, 2, fc.ACCOUNT, b"\0" * 16, ARGS)
    assert st == 0, st
    return oid


def bal(port, oid):
    st, _, _, body = fc.request(port, 1, fc.OP_GET_BALANCE, oid)
    return struct.unpack_from("<q", body, 0)[0] if st == 0 else f"st={st}"


def deposit(port, oid):
    return fc.request(port, 1, fc.OP_DEPOSIT, oid, struct.pack("<qQ", 1, 1))[0]


def first_args(p):
    a = p.args[0][:]
    i = a.index("--rejoin")
    del a[i:i + 2]
    return a


def stop(proc):
    if proc and proc.p.poll() is None:
        proc.signal(signal.SIGTERM)
        proc.p.wait(timeout=30)


def health(p, k):
    return th.fields(th.ask(p.adm[k], "HEALTH", 2)[0])


def wait(cond, t):
    end = time.time() + t
    while time.time() < end:
        if cond():
            return True
        time.sleep(0.1)
    return False


def setup():
    p = th.Pair()
    a = create(p.cli[0])
    port_a = p.cli[0]
    stop(p.nodes[1])
    stop(p.nodes[0])
    shutil.copytree(f"{p.work}/n0", f"{p.work}/copy")
    return p, a


def restart_pair(p):
    p.nodes[0] = th.Proc([f"{BUILD}/snc_server"] + first_args(p))
    assert th.wait_port(p.adm[0], proc=p.nodes[0]), p.nodes[0].text()
    p.nodes[1] = th.Proc([f"{BUILD}/snc_server", "--standby", str(p.b + 20)] + p.args[1])
    assert th.wait_port(p.adm[1], proc=p.nodes[1]), p.nodes[1].text()
    assert p.wait_ready(30), p.state()


def restore_and_start(p):
    shutil.rmtree(f"{p.work}/n0")
    shutil.copytree(f"{p.work}/copy", f"{p.work}/n0")
    os.unlink(f"{p.work}/n0/history")
    shutil.rmtree(f"{p.work}/n1")
    p.nodes[0] = th.Proc([f"{BUILD}/snc_server"] + first_args(p))
    up = th.wait_port(p.adm[0], timeout=20, proc=p.nodes[0])
    time.sleep(2)
    return up


def h1():
    p, a = setup()
    try:
        restart_pair(p)
        assert deposit(p.cli[0], a) == 0
        assert wait(lambda: p.wait_ready(1), 10)
        stop(p.nodes[1])
        stop(p.nodes[0])
        before = p.state()
        up = restore_and_start(p)
        h = health(p, 0)
        print(f"H1 restored n0: up={up} exited={p.nodes[0].p.poll()} role={h.get('role')} "
              f"a={bal(p.cli[0], a)} witnesses before={before} now={p.state()}")
        assert up and h.get("role") == "p" and bal(p.cli[0], a) == 1000 and before[1:] == (0, 0, False), (up, h, before)
        assert any("new history" in l for l in p.nodes[0].text().splitlines())
        p.nodes[1] = th.Proc([f"{BUILD}/snc_server", "--standby", str(p.b + 20)] + p.args[1]
                             + ["--seed-from", f"127.0.0.1:{p.b + 70}"])
        ready = p.wait_ready(30)
        assert ready, p.state()
        if ready:
            assert deposit(p.cli[0], a) == 0
            assert wait(lambda: p.wait_ready(1), 10)
            p.nodes[0].stop()
            prom = p.wait_promoted(20)
            assert prom and bal(p.cli[1], a) == 1001, (prom, p.state())
            print(f"H1: restored n0 starts as primary at term 0 with a new history, serves the copy (a = 1000), "
                  f"witnesses NOT READY until n1 is reseeded, then READY; n0 killed, n1 promoted serves a = 1001")
    finally:
        p.stop()
        shutil.rmtree(p.work, ignore_errors=True)


def h2():
    p, a = setup()
    try:
        restart_pair(p)
        p.nodes[0].stop()  # SIGKILL
        assert p.wait_promoted(20), p.state()
        assert deposit(p.cli[1], a) == 0
        stop(p.nodes[1])
        before = p.state()
        up = restore_and_start(p)
        h = health(p, 0) if up else {}
        log = p.nodes[0].text()
        assert before[1:3] == (1, 1) and h.get("role") == "f" and "was replaced" in log, (before, h, log[-600:])
        assert p.state()[1:3] == (1, 1)
        print(f"H2: copy at term 0, witnesses at term 1 naming n1: restored n0 starts, is told its term was replaced "
              f"and withdraws (role f, client ops {bal(p.cli[0], a)}); the witnesses are unchanged; fails closed, "
              f"no supported way back found")
    finally:
        p.stop()
        shutil.rmtree(p.work, ignore_errors=True)


if __name__ == "__main__":
    h1()
    h2()
