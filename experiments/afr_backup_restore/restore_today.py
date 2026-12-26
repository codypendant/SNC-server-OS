#!/usr/bin/env python3
"""What today's C++ server does when a plain copy of a stopped data directory is put back
(docs/AFR_BACKUP_RESTORE.md section 2). Evidence only: no engine change.

  R1  standalone node: a cold copy put back starts; writes acked after the copy are gone;
      the next create gets an ID from a fresh block above every earlier one.
  R2  sync pair, the primary's cold copy put back, the standby left as it was:
      a  the primary writes nothing before the standby reconnects: the standby is ahead
         and is refused (diverged), the primary stays degraded.
      b  the primary writes as many records as the lost ones, the last one byte-identical
         to the standby's last: the standby is accepted as in sync although it holds a
         record the primary does not, and once promoted serves a's deposit the primary lost.
      c  as b, with the copy's history file removed before the start (the declaration the
         design proposes): the primary forks a new history and the standby is refused.
  R3  sync pair, the STANDBY's cold copy (taken while the primary served) put back on its own
      node, history file removed, started as a primary (offline promotion): it starts, forks,
      takes a fresh block and serves the balances acked at the copy.

Exit 0 when every outcome matches the lines printed; 1 otherwise.
Usage: restore_today.py BUILD_DIR
"""
import os
import shutil
import signal
import struct
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402

BUILD = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "build")
af.BUILD = BUILD
ARGS = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")


def kv(adm, verb):
    return dict(x.split("=", 1) for x in (af.ask(adm, verb, 3) or "").split() if "=" in x)


def create(port):
    st, _, oid, _ = fc.request(port, 2, fc.ACCOUNT, b"\0" * 16, ARGS)
    assert st == 0, st
    return oid


def bal(port, oid):
    st, _, _, body = fc.request(port, 1, fc.OP_GET_BALANCE, oid)
    return (st, struct.unpack_from("<q", body, 0)[0] if st == 0 else None)


def deposit(port, oid):
    st = fc.request(port, 1, fc.OP_DEPOSIT, oid, struct.pack("<qQ", 1, 1))[0]
    assert st == 0, st


def space(d):
    best = None
    for name in ("superblock.a", "superblock.b"):
        b = open(f"{d}/{name}", "rb").read(40)
        if b[:8] == b"SNCSUPR1" and (best is None or b[16:24] > best[16:24]):
            best = b
    return best[24:40].hex()


class Run:
    def __init__(self):
        self.work = tempfile.mkdtemp(prefix="snc-restore-")
        self.procs = []
        lport = af.free_ports(1)[0]
        self.procs.append(af.Proc(witness_state.lease_authority(BUILD, str(lport), f"{self.work}/lease")))
        self.common = ["--objects", "4096", "--shards", "1", "--leases", f"127.0.0.1:{lport}",
                       "--lease-authority", witness_state.authority_id(BUILD, lport)]

    def start(self, args, adm):
        pr = af.Proc([f"{BUILD}/snc_server"] + args + self.common)
        self.procs.append(pr)
        assert af.wait_port(adm), pr.text()
        return pr

    def stop(self, pr, sig=signal.SIGTERM):
        pr.signal(sig)
        pr.p.wait(timeout=30)

    def put_back(self, src, dst):
        shutil.rmtree(dst)
        shutil.copytree(src, dst)

    def close(self):
        for pr in self.procs:
            pr.stop()
        shutil.rmtree(self.work, ignore_errors=True)


def ids(oid):
    hi, lo = struct.unpack("<QQ", oid)
    return f"{hi:016x}{lo:016x}"


def r1():
    r = Run()
    try:
        cli, adm = af.free_ports(2)
        d = f"{r.work}/d"
        args = ["--port", str(cli), "--admin-port", str(adm), "--data-dir", d]
        n = r.start(args, adm)
        a = create(cli)
        r.stop(n)
        shutil.copytree(d, f"{r.work}/copy")
        n = r.start(args, adm)
        deposit(cli, a)
        b = create(cli)
        assert bal(cli, a) == (0, 1001)
        r.stop(n)
        r.put_back(f"{r.work}/copy", d)
        n = r.start(args, adm)
        got_a, got_b = bal(cli, a), bal(cli, b)
        c = create(cli)
        warned = [l for l in n.lines if "restor" in l.lower() or "rolled back" in l.lower()]
        assert got_a == (0, 1000) and got_b[0] == fc.E_NOT_FOUND, (got_a, got_b)
        assert c not in (a, b) and ids(c) > ids(b), (ids(a), ids(b), ids(c))
        assert not warned, warned
        r.stop(n)
        print(f"R1: started with no warning; deposit acked after the copy lost (a = {got_a[1]}); "
              f"b {ids(b)} not found; next create {ids(c)} > b (fresh block)")
    finally:
        r.close()


def r2(variant):
    r = Run()
    try:
        p_cli, p_adm, s_cli, s_adm, r_s, r_p = af.free_ports(6)
        pdir, sdir = f"{r.work}/p", f"{r.work}/s"
        p_args = ["--port", str(p_cli), "--admin-port", str(p_adm), "--data-dir", pdir,
                  "--replica-of", f"127.0.0.1:{r_s}", "--replica-timeout-ms", "300"]
        s_args = ["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir,
                  "--standby", str(r_s), "--replica-of", f"127.0.0.1:{r_p}"]
        P = r.start(p_args, p_adm)
        s_args += ["--space-uuid", space(pdir)]
        S = r.start(s_args, s_adm)
        a, b, c = create(p_cli), create(p_cli), create(p_cli)
        fc.wait(lambda: kv(p_adm, "STATUS").get("degraded") == "0", "in sync")
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S caught up")
        r.stop(S)
        r.stop(P)
        shutil.copytree(pdir, f"{r.work}/copy")  # the cold backup
        P = r.start(p_args, p_adm)
        S = r.start(s_args, s_adm)
        fc.wait(lambda: kv(p_adm, "STATUS").get("degraded") == "0", "in sync again")
        deposit(p_cli, a)  # after the backup: lost by the restore
        deposit(p_cli, b)
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S acked a, b")
        r.stop(S)
        r.stop(P)
        r.put_back(f"{r.work}/copy", pdir)
        if variant == "c":
            os.unlink(f"{pdir}/history")
        P = r.start(p_args, p_adm)
        if variant in ("b", "c"):
            deposit(p_cli, c)  # same LSN as a's deposit, another record
            deposit(p_cli, b)  # same LSN, object, version and balance as b's: same bytes
        n = len(P.lines)
        S = r.start(s_args, s_adm)
        time.sleep(2.0)
        st = kv(p_adm, "STATUS")
        if variant == "c":
            assert any("new history" in l for l in P.lines), P.text()
            assert st.get("degraded") == "1", st
            assert any("another history" in l for l in S.lines), S.text()
            print("R2c: history file removed before the start: new history; the standby is refused "
                  "(\"another history\"), the primary stays degraded until it is reseeded")
            return
        if variant == "a":
            assert st.get("degraded") == "1", st
            print(f"R2a: standby ahead of the put-back primary: not admitted (degraded={st.get('degraded')}); "
                  f"primary log: {[l for l in P.lines[n:] if 'standby' in l][:2]}")
            return
        assert st.get("degraded") == "0", st
        deposit(p_cli, c)
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S acked")
        want = (bal(p_cli, a)[1], bal(p_cli, b)[1], bal(p_cli, c)[1])
        r.stop(P, signal.SIGKILL)
        S.signal(signal.SIGUSR1)
        fc.wait(lambda: kv(s_adm, "STATUS").get("role") == "p", "S promoted")
        got = (bal(s_cli, a)[1], bal(s_cli, b)[1], bal(s_cli, c)[1])
        assert want == (1000, 1001, 1002) and got == (1001, 1001, 1002), (want, got)
        print(f"R2b: standby admitted in sync after the put-back; primary served a,b,c = {want}; "
              f"promoted standby serves {got}: a's deposit, lost by the restore, is back (records carry the full image, so c and b agree)")
    finally:
        r.close()


def r3():
    r = Run()
    try:
        p_cli, p_adm, s_cli, s_adm, r_s, r_p = af.free_ports(6)
        pdir, sdir = f"{r.work}/p", f"{r.work}/s"
        p_args = ["--port", str(p_cli), "--admin-port", str(p_adm), "--data-dir", pdir,
                  "--replica-of", f"127.0.0.1:{r_s}", "--replica-timeout-ms", "300"]
        s_args = ["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir,
                  "--standby", str(r_s), "--replica-of", f"127.0.0.1:{r_p}"]
        P = r.start(p_args, p_adm)
        s_args += ["--space-uuid", space(pdir)]
        S = r.start(s_args, s_adm)
        a = create(p_cli)
        deposit(p_cli, a)
        fc.wait(lambda: kv(p_adm, "STATUS").get("degraded") == "0", "in sync")
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S caught up")
        r.stop(S)
        shutil.copytree(sdir, f"{r.work}/copy")  # the backup, the primary still serving
        deposit(p_cli, a)
        r.stop(P)
        shutil.rmtree(pdir)
        shutil.rmtree(sdir)
        shutil.copytree(f"{r.work}/copy", sdir)
        os.unlink(f"{sdir}/history")
        N = r.start(["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir], s_adm)
        got = bal(s_cli, a)
        b = create(s_cli)
        assert got == (0, 1001) and ids(b) > ids(a), (got, ids(a), ids(b))
        assert any("new history" in l for l in N.lines), N.text()
        r.stop(N)
        print(f"R3: the standby's copy started as primary: new history, a = {got[1]} (as at the copy), "
              f"next create {ids(b)} from a fresh block")
    finally:
        r.close()


if __name__ == "__main__":
    try:
        r1()
        r2("a")
        r2("b")
        r2("c")
        r3()
    except AssertionError as e:
        print("OUTCOME CHANGED:", e)
        sys.exit(1)
