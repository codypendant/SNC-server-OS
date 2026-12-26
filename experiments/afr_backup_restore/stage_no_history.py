#!/usr/bin/env python3
"""Duet's BR-2 suggestion (docs/handoff/BR_Owner_Decision.md): delete `history` in the stage at
backup time, so a copy made by the procedure never carries it, and restore WITHOUT the separate
delete step.

  S1  standalone: the stage put back and started: new history, the copy's state, a fresh block.
  S2  pair, the primary's stage put back, the standby left as it was, the primary writing up to a
      byte-identical tail (R2b's setup): new history, the standby refused, no silent divergence.
  S3  pair, the standby's stage put back on its node and started as a primary (offline
      promotion, R3): new history, the balances acked at the copy.
  S4  pair, the standby's stage put back on the standby node and started as a standby while the
      primary serves (a wrong restore): the standby refuses to start and says reseed.

Exit 0 when every outcome matches; 1 otherwise.  Usage: stage_no_history.py BUILD_DIR
"""
import os
import shutil
import signal
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import restore_today as rt  # noqa: E402
from restore_today import af, fc, bal, create, deposit, ids, kv, space  # noqa: E402


def stage(src, dst):
    shutil.copytree(src, dst)
    os.unlink(f"{dst}/history")


def s1():
    r = rt.Run()
    try:
        cli, adm = af.free_ports(2)
        d = f"{r.work}/d"
        args = ["--port", str(cli), "--admin-port", str(adm), "--data-dir", d]
        n = r.start(args, adm)
        a = create(cli)
        r.stop(n)
        stage(d, f"{r.work}/stage")
        n = r.start(args, adm)
        deposit(cli, a)
        b = create(cli)
        r.stop(n)
        r.put_back(f"{r.work}/stage", d)
        n = r.start(args, adm)
        got = bal(cli, a)
        c = create(cli)
        assert got == (0, 1000) and ids(c) > ids(b), (got, ids(b), ids(c))
        assert any("new history" in l for l in n.lines), n.text()
        r.stop(n)
        print(f"S1: standalone stage put back: new history, a = {got[1]} (as at the copy), next create from a fresh block")
    finally:
        r.close()


def pair(r):
    p_cli, p_adm, s_cli, s_adm, r_s, r_p = af.free_ports(6)
    pdir, sdir = f"{r.work}/p", f"{r.work}/s"
    p_args = ["--port", str(p_cli), "--admin-port", str(p_adm), "--data-dir", pdir,
              "--replica-of", f"127.0.0.1:{r_s}", "--replica-timeout-ms", "300"]
    s_args = ["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir,
              "--standby", str(r_s), "--replica-of", f"127.0.0.1:{r_p}"]
    P = r.start(p_args, p_adm)
    s_args += ["--space-uuid", space(pdir)]
    S = r.start(s_args, s_adm)
    return P, S, p_args, s_args, p_cli, p_adm, s_cli, s_adm, pdir, sdir


def s2():
    r = rt.Run()
    try:
        P, S, p_args, s_args, p_cli, p_adm, s_cli, s_adm, pdir, sdir = pair(r)
        a, b, c = create(p_cli), create(p_cli), create(p_cli)
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S caught up")
        r.stop(S)
        r.stop(P)
        stage(pdir, f"{r.work}/stage")
        P = r.start(p_args, p_adm)
        S = r.start(s_args, s_adm)
        fc.wait(lambda: kv(p_adm, "STATUS").get("degraded") == "0", "in sync again")
        deposit(p_cli, a)
        deposit(p_cli, b)
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S acked a, b")
        r.stop(S)
        r.stop(P)
        r.put_back(f"{r.work}/stage", pdir)
        P = r.start(p_args, p_adm)
        deposit(p_cli, c)
        deposit(p_cli, b)
        S = r.start(s_args, s_adm)
        time.sleep(2.0)
        assert any("new history" in l for l in P.lines), P.text()
        assert kv(p_adm, "STATUS").get("degraded") == "1"
        assert any("another history" in l for l in S.lines), S.text()
        print("S2: primary's stage put back with no delete step: new history; the unreseeded standby is refused")
    finally:
        r.close()


def s3_s4(promote):
    r = rt.Run()
    try:
        P, S, p_args, s_args, p_cli, p_adm, s_cli, s_adm, pdir, sdir = pair(r)
        a = create(p_cli)
        deposit(p_cli, a)
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S caught up")
        r.stop(S)
        stage(sdir, f"{r.work}/stage")
        deposit(p_cli, a)
        if promote:
            r.stop(P)
            shutil.rmtree(pdir)
            r.put_back(f"{r.work}/stage", sdir)
            N = r.start(["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir], s_adm)
            got = bal(s_cli, a)
            assert got == (0, 1001) and any("new history" in l for l in N.lines), (got, N.text())
            print(f"S3: standby's stage started as primary: new history, a = {got[1]} (as at the copy)")
            return
        r.put_back(f"{r.work}/stage", sdir)
        S = af.Proc([f"{rt.BUILD}/snc_server"] + s_args + r.common)
        r.procs.append(S)
        S.p.wait(timeout=30)
        assert S.p.returncode != 0 and "no history file" in S.text() and "--seed-from" in S.text(), S.text()
        assert bal(p_cli, a) == (0, 1002)
        print(f"S4: standby's stage started as a standby: refused (exit {S.p.returncode}, \"no history file ... "
              f"reseed\"); the primary still serves a = 1002")
    finally:
        r.close()


if __name__ == "__main__":
    try:
        s1()
        s2()
        s3_s4(True)
        s3_s4(False)
    except AssertionError as e:
        print("OUTCOME CHANGED:", e)
        sys.exit(1)
