#!/usr/bin/env python3
"""Does a default sync pair acknowledge writes that are on one copy only?

Usage: [SNC_BUILD=build] repro.py CASE TIMEOUT
  CASE     standby    witness HA pair: SIGKILL the standby, then write to the primary
           resume     the same, then SIGKILL the primary too and restart it with --resume-single-copy
           failover   witness HA pair: SIGKILL the primary, then write to the promoted standby
           failover-n the same, the standby started without --replica-of
           static     --replica-of without --witness: start, SIGKILL the standby, write
           static-opt static with --accept-acked-write-loss
  TIMEOUT  default (no --replica-timeout-ms on the command line) or a value in ms; A/B sets node 0 / node 1

Each deposit is one request on one connection, kept open to the end of the run (across the rejoin); only a request
refused with E_STALE is sent again. The final balance must be the start plus one per OK.
"""
import os
import shutil
import signal
import struct
import sys
import tempfile
import threading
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
            per_node = (TIMEOUT.split("/") * 2)[:2]
            timeout = per_node[args[args.index("--cpus") + 1] not in ("0,1",)]
            if timeout != "default":
                args += ["--replica-timeout-ms", timeout]
            if CASE == "failover-n" and "--standby" in args:
                args = cut_flag(args, "--replica-of")
        super().__init__(args)


th.Proc, real_proc = Proc, th.Proc


def send(port, op, oid, args=b"", timeout=1.0):
    try:
        return lib.call(port, lib.frame(lib.EXEC, op, args, target=oid), timeout)
    except (OSError, EOFError):
        return {"status": None}


def name(status):
    return STATUS_NAMES.get(status, status)


class Deposit:
    """One deposit of 1, on its own connection until it is answered; sent again only after E_STALE (not applied)."""

    def __init__(self, port, oid):
        self.port, self.oid, self.stale, self.reply, self.took = port, oid, 0, None, None
        self.t0 = time.time()
        self.done = threading.Event()
        threading.Thread(target=self._run, daemon=True).start()

    def _run(self):
        while time.time() - self.t0 < 120:
            r = send(self.port, lib.DEPOSIT, self.oid, struct.pack("<qQ", 1, 0), timeout=120)
            if r["status"] != 12:
                self.reply, self.took = r, time.time() - self.t0
                self.done.set()
                return
            self.stale += 1
            time.sleep(0.05)

    def ok(self, timeout):
        return self.done.wait(timeout) and self.reply["status"] == 0

    def show(self, what):
        stale = f" ({self.stale} E_STALE first)" if self.stale else ""
        if not self.done.is_set():
            print(f"{what}: no OK in {time.time() - self.t0:.0f} s{stale}, still open")
        else:
            print(f"{what}: {name(self.reply['status'])} after {self.took:.1f} s{stale}")


def show_reply(tag, r):
    print(f"{tag}: status={name(r['status'])} flags={r.get('flags')} body_bytes={len(r.get('body', b''))}")


def surfaces(tag, adm):
    print(f"{tag} HEALTH role: {th.fields(th.ask(adm, 'HEALTH')[0]).get('role')}")
    print(f"{tag} STATUS: {th.ask(adm, 'STATUS')[0]}")


def measure(port, adm, oid, other, what):
    first = Deposit(port, oid)
    first.done.wait(WINDOW_S)
    first.show(f"write sent at {what}")
    if first.done.is_set():
        show_reply("reply on one copy", first.reply)
    late = Deposit(port, oid)
    late.done.wait(2)
    late.show("write sent later")
    print("read of the object just written:", name(send(port, lib.GET_BALANCE, oid)["status"]))
    print("read of an object with no write since:", name(send(port, lib.GET_BALANCE, other)["status"]))
    surfaces("one copy", adm)
    return [first, late]


def create(port):
    end = time.time() + 15
    while True:
        r = lib.call(port, lib.frame(lib.CREATE, lib.ACCOUNT, lib.account(os.urandom(8).hex().encode())))
        if r["status"] == 0 or time.time() > end:
            assert r["status"] == 0, r
            return r["id"]
        time.sleep(0.05)


def healthy(port, adm, oid):
    d = Deposit(port, oid)
    assert d.ok(WINDOW_S)
    show_reply("reply on two copies", d.reply)
    surfaces("two copies", adm)


def ha():
    pr = th.Pair()
    try:
        oid, other = create(pr.cli[0]), create(pr.cli[0])
        healthy(pr.cli[0], pr.adm[0], oid)
        dead, alive = (1, 0) if CASE in ("standby", "resume") else (0, 1)
        pr.nodes[dead].signal(signal.SIGKILL)
        pr.nodes[dead].p.wait()
        if CASE == "resume":
            pr.nodes[0].signal(signal.SIGKILL)
            pr.nodes[0].p.wait()
            pr.nodes[0] = Proc([f"{th.BUILD}/snc_server"] + pr.args[0] + ["--resume-single-copy", "0"])
            assert th.wait_port(pr.adm[0], 30, pr.nodes[0]), pr.nodes[0].text()
            print("primary restarted with --resume-single-copy 0")
        elif CASE != "standby":
            assert pr.wait_promoted(20), pr.nodes[1].text()
            print("promoted: node 1")
        writes = measure(pr.cli[alive], pr.adm[alive], oid, other,
                         {"standby": "the standby's death", "resume": "the restart"}.get(CASE, "the failover"))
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
        waited = [d for d in writes if not d.done.is_set()]
        ok = [d.ok(30) for d in writes]
        for d in waited:
            d.show("the other node is back; the write held open")
        print("READY again:", pr.wait_ready(30) is not None)
        end = time.time() + 10
        while (bal := lib.balance(pr.cli[alive], oid)) is None and time.time() < end:
            time.sleep(0.05)
        print("balance", bal, "expected", 1001 + sum(ok))
        assert bal == 1001 + sum(ok)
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
