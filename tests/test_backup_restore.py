#!/usr/bin/env python3
"""The backup and restore procedure of docs/BACKUP_RESTORE.md (owner decision
docs/handoff/BR_Owner_Decision.md), with real processes.

  B    the supported static pair (sync, --replica-timeout-ms 0; owner decision
       PL-6/B): a write sent while the standby is stopped for its copy waits,
       and completes once the standby is back.
  R2c, R3 and S4 run the pair with --accept-acked-write-loss (the opt-in):
       each needs its primary to serve alone.
  R2c  static pair, the primary's stage put back over a standby that holds
       later writes (the AFR-R-55 setup): new history, the standby refused.
  R3   static pair, the standby's stage started as the primary: step 1's
       authority check passes, new history, the balances at the copy, and
       the next ID is above one minted on the primary after the copy.
  S4   the standby's stage started as a standby (a wrong restore): refused.
  H1   witness-HA pair, no failover since the copy: restored n0 serves,
       n1 reseeded, n0 killed, n1 promoted.
  H2   witness-HA pair, a failover since the copy: restored n0 is fenced
       (an expected refusal; witness HA is outside the procedure).
Usage: test_backup_restore.py BUILD_DIR [CASE...]
"""
import os
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
import test_health as th  # noqa: E402
import witness_state  # noqa: E402

BUILD = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "build")
af.BUILD = th.BUILD = BUILD
ARGS = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")


def create(port):
    st, _, oid, _ = fc.request(port, 2, fc.ACCOUNT, b"\0" * 16, ARGS)
    assert st == 0, st
    return oid


def bal(port, oid):
    st, _, _, body = fc.request(port, 1, fc.OP_GET_BALANCE, oid)
    return struct.unpack_from("<q", body, 0)[0] if st == 0 else f"st={st}"


def deposit(port, oid):
    assert fc.request(port, 1, fc.OP_DEPOSIT, oid, struct.pack("<qQ", 1, 1))[0] == 0


def kv(adm, verb):
    return dict(x.split("=", 1) for x in (af.ask(adm, verb, 3) or "").split() if "=" in x)


def backup(src, stage):
    """Backup steps 3-5 on a stopped directory."""
    subprocess.run(["cp", "-a", "--reflink=never", src, stage], check=True)
    os.unlink(f"{stage}/history")


def restore(stage, dst):
    """Restore steps 3-4: replace the whole directory."""
    shutil.rmtree(dst, ignore_errors=True)
    subprocess.run(["cp", "-a", "--reflink=never", stage, dst], check=True)
    assert not os.path.exists(f"{dst}/history")


def ctl(*a):
    return subprocess.run([f"{BUILD}/snc_ctl", *a], capture_output=True, text=True, check=True).stdout


class Static:
    def __init__(self, sync0=False):
        self.work = tempfile.mkdtemp(prefix="snc-br-")
        self.procs = []
        self.lport = af.free_ports(1)[0]
        self.procs.append(af.Proc(witness_state.lease_authority(BUILD, str(self.lport), f"{self.work}/lease")))
        self.common = ["--objects", "4096", "--shards", "1", "--leases", f"127.0.0.1:{self.lport}",
                       "--lease-authority", witness_state.authority_id(BUILD, self.lport)]
        self.p_cli, self.p_adm, self.s_cli, self.s_adm, r_s, r_p = af.free_ports(6)
        self.pdir, self.sdir = f"{self.work}/p", f"{self.work}/s"
        self.p_args = ["--port", str(self.p_cli), "--admin-port", str(self.p_adm), "--data-dir", self.pdir,
                       "--replica-of", f"127.0.0.1:{r_s}"]
        self.s_args = ["--port", str(self.s_cli), "--admin-port", str(self.s_adm), "--data-dir", self.sdir,
                       "--standby", str(r_s), "--replica-of", f"127.0.0.1:{r_p}"]
        self.common += ["--replica-timeout-ms", "0"] if sync0 else ["--replica-timeout-ms", "300",
                                                                    "--accept-acked-write-loss"]
        self.P = self.start(self.p_args, self.p_adm)
        sb = open(f"{self.pdir}/superblock.a", "rb").read(40)
        self.s_args += ["--space-uuid", sb[24:40].hex()]
        self.S = self.start(self.s_args, self.s_adm)

    def start(self, args, adm):
        pr = af.Proc([f"{BUILD}/snc_server"] + args + self.common)
        self.procs.append(pr)
        assert af.wait_port(adm), pr.text()
        return pr

    def stop(self, pr):
        pr.signal(signal.SIGTERM)
        pr.p.wait(timeout=30)

    def synced(self):
        fc.wait(lambda: kv(self.p_adm, "STATUS").get("degraded") == "0", "in sync")
        fc.wait(lambda: kv(self.p_adm, "RESOURCES").get("wal_unacked") == "0", "S caught up")

    def close(self):
        for pr in self.procs:
            pr.stop()
        shutil.rmtree(self.work, ignore_errors=True)


def sync_backup():
    g = Static(sync0=True)
    try:
        a = create(g.p_cli)
        g.synced()
        g.stop(g.S)
        got = []
        t = threading.Thread(target=lambda: got.append(fc.request(g.p_cli, 1, fc.OP_DEPOSIT, a,
                                                                  struct.pack("<qQ", 1, 1), timeout=60)[0]))
        t.start()
        fc.wait(lambda: kv(g.p_adm, "RESOURCES").get("waiters") == "1", "the deposit waits on the primary")
        time.sleep(1.5)  # well past the opt-in pair's 300 ms: there it would have been answered
        backup(g.sdir, f"{g.work}/stage")
        assert t.is_alive() and not got and kv(g.p_adm, "RESOURCES").get("waiters") == "1", got
        g.S = g.start(g.s_args, g.s_adm)
        t.join(30)
        assert got == [0] and bal(g.p_cli, a) == 1001, got
        g.synced()
        print("B: a write sent while the standby was stopped waited, then completed once it was back")
    finally:
        g.close()


def r2c():
    g = Static()
    try:
        a, b, c = create(g.p_cli), create(g.p_cli), create(g.p_cli)
        g.synced()
        g.stop(g.S)
        g.stop(g.P)
        backup(g.pdir, f"{g.work}/stage")
        g.P = g.start(g.p_args, g.p_adm)
        g.S = g.start(g.s_args, g.s_adm)
        deposit(g.p_cli, a)
        deposit(g.p_cli, b)
        g.synced()
        g.stop(g.S)
        g.stop(g.P)
        restore(f"{g.work}/stage", g.pdir)
        g.P = g.start(g.p_args, g.p_adm)
        deposit(g.p_cli, c)
        deposit(g.p_cli, b)
        g.S = g.start(g.s_args, g.s_adm)
        time.sleep(2.0)
        assert any("new history" in l for l in g.P.lines), g.P.text()
        assert kv(g.p_adm, "STATUS").get("degraded") == "1"
        assert any("another history" in l for l in g.S.lines), g.S.text()
        print("R2c: new history; the unreseeded standby refused")
    finally:
        g.close()


def standby_stage(wrong):
    g = Static()
    try:
        a = create(g.p_cli)
        deposit(g.p_cli, a)
        g.synced()
        g.stop(g.S)
        backup(g.sdir, f"{g.work}/stage")
        deposit(g.p_cli, a)
        x = create(g.p_cli)
        if wrong:
            restore(f"{g.work}/stage", g.sdir)
            S = af.Proc([f"{BUILD}/snc_server"] + g.s_args + g.common)
            g.procs.append(S)
            S.p.wait(timeout=30)
            assert S.p.returncode != 0 and S.wait_for("no history file", 5), S.text()
            assert bal(g.p_cli, a) == 1002
            print("S4: the standby's stage started as a standby: refused, reseed")
            return
        g.stop(g.P)
        pinned = ctl("high-water", f"{g.work}/stage").split()[2]
        assert pinned == "file=" + ctl("--control", f"127.0.0.1:{g.lport}", "lease-authority").strip(), pinned
        shutil.rmtree(g.pdir)
        restore(f"{g.work}/stage", g.sdir)
        N = g.start(["--port", str(g.s_cli), "--admin-port", str(g.s_adm), "--data-dir", g.sdir], g.s_adm)
        assert bal(g.s_cli, a) == 1001 and any("new history" in l for l in N.lines), N.text()
        b = create(g.s_cli)
        assert struct.unpack("<QQ", b) > struct.unpack("<QQ", x) > struct.unpack("<QQ", a), (b.hex(), x.hex())
        print("R3: authority matches the stage's; the standby's stage started as primary: new history, a = 1001")
    finally:
        g.close()


def stop(proc):
    if proc and proc.p.poll() is None:
        proc.signal(signal.SIGTERM)
        proc.p.wait(timeout=30)


def first_args(p):
    a = p.args[0][:]
    i = a.index("--rejoin")
    del a[i:i + 2]
    return a


def ha(failover):
    p = th.Pair()
    try:
        a = create(p.cli[0])
        stop(p.nodes[1])
        stop(p.nodes[0])
        backup(f"{p.work}/n0", f"{p.work}/stage")
        p.nodes[1] = th.Proc([f"{BUILD}/snc_server", "--standby", str(p.b + 20)] + p.args[1])
        assert th.wait_port(p.adm[1], proc=p.nodes[1]), p.nodes[1].text()
        p.nodes[0] = th.Proc([f"{BUILD}/snc_server"] + first_args(p))
        assert th.wait_port(p.adm[0], proc=p.nodes[0]), p.nodes[0].text()
        assert p.wait_ready(30), p.state()
        if failover:
            p.nodes[0].stop()
            assert p.wait_promoted(20), p.state()
            p.rejoin(0)
            assert p.wait_ready(30, term=1), p.state()
            deposit(p.cli[1], a)
            stop(p.nodes[0])
        else:
            deposit(p.cli[0], a)
            assert p.wait_ready(10), p.state()
            stop(p.nodes[0])
        stop(p.nodes[1])
        before = p.state()
        restore(f"{p.work}/stage", f"{p.work}/n0")
        shutil.rmtree(f"{p.work}/n1")
        # Its standby is gone until reseeded: the record names n0 primary,
        # so the operator's override serves the one copy (AFR-R-56).
        resume = [] if failover else ["--resume-single-copy", str(before[1])]
        p.nodes[0] = th.Proc([f"{BUILD}/snc_server"] + first_args(p) + resume)
        up = th.wait_port(p.adm[0], timeout=20, proc=p.nodes[0])
        time.sleep(2)
        h = th.fields(th.ask(p.adm[0], "HEALTH", 2)[0]) if up else {}
        if failover:
            # The record names n1 primary at a newer term: n0 refuses before
            # it serves (AFR-R-56 S3).
            rc = p.nodes[0].p.wait(timeout=30)
            assert before[1:3] == (1, 1) and rc == 6 and "name the other node primary" in p.nodes[0].text(), \
                (before, rc, p.nodes[0].text())
            assert p.state()[1:3] == (1, 1)
            print("H2: a failover since the copy: restored n0 refused (exit 6), witnesses unchanged")
            return
        assert up and h.get("role") == "p" and bal(p.cli[0], a) == 1000, (up, h)
        assert "new history" in p.nodes[0].text()
        p.nodes[1] = th.Proc([f"{BUILD}/snc_server", "--standby", str(p.b + 20)] + p.args[1]
                             + ["--seed-from", f"127.0.0.1:{p.b + 70}"])
        assert p.wait_ready(30), p.state()
        deposit(p.cli[0], a)
        assert p.wait_ready(10), p.state()
        p.nodes[0].stop()
        assert p.wait_promoted(20) and bal(p.cli[1], a) == 1001, p.state()
        print("H1: restored n0 serves a = 1000, n1 reseeded, n0 killed, n1 promoted serves a = 1001")
    finally:
        p.stop()
        shutil.rmtree(p.work, ignore_errors=True)


CASES = {"B": sync_backup, "R2c": r2c, "R3": lambda: standby_stage(False), "S4": lambda: standby_stage(True),
         "H1": lambda: ha(False), "H2": lambda: ha(True)}

if __name__ == "__main__":
    for name in sys.argv[2:] or CASES:
        CASES[name]()
