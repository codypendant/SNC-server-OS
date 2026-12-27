#!/usr/bin/env python3
"""Does a default sync pair acknowledge writes that are on one copy only?

Usage: [SNC_BUILD=build] repro.py CASE TIMEOUT
  CASE     standby    witness HA pair: SIGKILL the standby, then write to the primary
           failover   witness HA pair: SIGKILL the primary, then write to the promoted standby
           failover-n the same, the standby started without --replica-of
           static     --replica-of without --witness: start, SIGKILL the standby, write
           static-opt static with --accept-acked-write-loss
  TIMEOUT  default (no --replica-timeout-ms on any command line) or a value in ms
"""
import os
import shutil
import signal
import struct
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.join(HERE, "..", "..")
os.environ.setdefault("SNC_BUILD", os.path.join(REPO, "build"))
CASE, TIMEOUT = sys.argv[1], sys.argv[2]
sys.path[:0] = [os.path.join(REPO, "tests"), os.path.join(REPO, "experiments", "afr_r41_r45")]
sys.argv = [sys.argv[0], os.environ["SNC_BUILD"]]
import test_health as th  # noqa: E402
import lib  # noqa: E402
from witness_state import authority_id, lease_authority  # noqa: E402

WINDOW_S = 12
STATUS_NAMES = {0: "OK", 12: "E_STALE", None: "no answer"}


def cut_flag(args, flag):
    while flag in args:
        i = args.index(flag)
        args = args[:i] + args[i + 2:]
    return args


class Proc(th.Proc):
    def __init__(self, args):
        if args[0].endswith("snc_server"):
            args = cut_flag(list(args), "--replica-timeout-ms")
            if TIMEOUT != "default":
                args += ["--replica-timeout-ms", TIMEOUT]
            if CASE == "failover-n" and "--standby" in args:
                args = cut_flag(args, "--replica-of")
        super().__init__(args)


th.Proc, real_proc = Proc, th.Proc


def send(port, op, oid, args=b"", timeout=1.0):
    try:
        return lib.call(port, lib.frame(lib.EXEC, op, args, target=oid), timeout)
    except OSError:
        return {"status": None}


def name(status):
    return STATUS_NAMES.get(status, status)


def write_until_ok(port, oid, window):
    """Sends one deposit; on E_STALE or no answer within 1 s sends another,
    until one answers OK. Returns (seconds to the OK or None, reply, statuses seen)."""
    t0, seen = time.time(), []
    while time.time() - t0 < window:
        r = send(port, lib.DEPOSIT, oid, struct.pack("<qQ", 1, 0))
        if not seen or seen[-1] != name(r["status"]):
            seen.append(name(r["status"]))
        if r["status"] == 0:
            return time.time() - t0, r, seen
        time.sleep(0.05)
    return None, r, seen


def show_reply(tag, r):
    print(f"{tag}: status={name(r['status'])} flags={r.get('flags')} body_bytes={len(r.get('body', b''))}")


def surfaces(tag, adm):
    print(f"{tag} HEALTH role: {th.fields(th.ask(adm, 'HEALTH')[0]).get('role')}")
    print(f"{tag} STATUS: {th.ask(adm, 'STATUS')[0]}")


def measure(port, adm, oid, other, what):
    t, r, seen = write_until_ok(port, oid, WINDOW_S)
    if t is None:
        print(f"WRITE after {what}: NOT acknowledged in {WINDOW_S} s; answers seen: {seen}")
    else:
        print(f"WRITE after {what}: ACKNOWLEDGED on one copy after {t:.1f} s; answers seen: {seen}")
        show_reply("reply on one copy", r)
    print("read of an object with no write since:", name(send(port, lib.GET_BALANCE, other)["status"]))
    surfaces("one copy", adm)
    return t


def create(port):
    end = time.time() + 15
    while True:
        r = lib.call(port, lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(os.urandom(8).hex().encode())))
        if r["status"] == 0 or time.time() > end:
            assert r["status"] == 0, r
            return r["id"]
        time.sleep(0.05)


def healthy(port, adm, oid):
    t, r, _ = write_until_ok(port, oid, WINDOW_S)
    assert t is not None
    show_reply("reply on two copies", r)
    surfaces("two copies", adm)


def ha():
    pr = th.Pair()
    try:
        oid, other = create(pr.cli[0]), create(pr.cli[0])
        healthy(pr.cli[0], pr.adm[0], oid)
        dead, alive = (1, 0) if CASE == "standby" else (0, 1)
        pr.nodes[dead].signal(signal.SIGKILL)
        pr.nodes[dead].p.wait()
        if CASE != "standby":
            assert pr.wait_promoted(20), pr.nodes[1].text()
            print("promoted: node 1")
        measure(pr.cli[alive], pr.adm[alive], oid, other, "the standby's death" if dead else "the failover")
        print("witness record (version, term, primary, NOT READY):", pr.state())
        for l in pr.nodes[alive].lines:
            if "without" in l:
                print("log:", l)
        if CASE == "failover-n":
            return
        args = pr.args[0] if dead == 0 else ["--standby", str(pr.b + 20)] + pr.args[1]
        if dead:
            args = cut_flag(args, "--rejoin")
        pr.nodes[dead] = Proc([f"{th.BUILD}/snc_server"] + args)
        t, _, _ = write_until_ok(pr.cli[alive], oid, 30)
        print("the other node is back: write acknowledged", t is not None, "| READY again:", pr.wait_ready(30) is not None)
    finally:
        pr.stop()


def static():
    work = tempfile.mkdtemp(prefix="snc-static-")
    b = th.free_block(100)
    procs = []
    try:
        w = real_proc(lease_authority(th.BUILD, str(b + 90), f"{work}/w"))
        procs.append(w)
        assert th.wait_port(b + 90, 10, w), w.text()
        common = ["--objects", "100000", "--shards", "2", "--leases", f"127.0.0.1:{b + 90}", "--lease-authority",
                  authority_id(th.BUILD, f"127.0.0.1:{b + 90}")]
        if CASE == "static-opt":
            common.append("--accept-acked-write-loss")
        p = Proc([f"{th.BUILD}/snc_server", "--cpus", "0,1", "--port", str(b), "--data-dir", f"{work}/p", "--admin-port",
                  str(b + 40), "--replica-of", f"127.0.0.1:{b + 20}"] + common)
        procs.append(p)
        if not th.wait_port(b + 40, 20, p):
            print("primary start: exit", p.p.wait(5), "|", p.text().splitlines()[-1])
            return
        uuid = th.fields(th.ask(b + 40, "HEALTH")[0])["uuid"]
        s = Proc([f"{th.BUILD}/snc_server", "--standby", str(b + 20), "--cpus", "2,3", "--port", str(b + 10), "--data-dir",
                  f"{work}/s", "--admin-port", str(b + 50), "--space-uuid", uuid] + common)
        procs.append(s)
        assert th.wait_port(b + 50, 20, s), s.text()
        oid, other = create(b), create(b)
        healthy(b, b + 40, oid)
        s.signal(signal.SIGKILL)
        s.p.wait()
        measure(b, b + 40, oid, other, "the standby's death")
    finally:
        for x in reversed(procs):
            x.stop()
        shutil.rmtree(work, ignore_errors=True)


print(f"== case {CASE}, --replica-timeout-ms {TIMEOUT}")
static() if CASE.startswith("static") else ha()
