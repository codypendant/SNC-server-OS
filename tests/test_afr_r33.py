#!/usr/bin/env python3
"""AFR-R-33 with real snc_server processes (one shard, sync pair).

S is stopped; P runs a transfer alone; P stops and the transfer's closing
record is torn; P restarts and forks its history (T2 base).
  T2  S rejoins unreseeded: refused for its history, installs nothing from
      P, and P never reports it in sync. Variant "later" (a deposit on P
      before S rejoins) runs in main; t2() runs "alone" (none), "sync" (a
      deposit after S rejoins) and "heal" (two); each then promotes S, which
      serves neither half of the torn transfer.
  T4  P checkpoints until the hole's segment is reclaimed and restarts
      twice; S reconnects: refused again.
  T3  failback: copies of both directories, S promoted, P as its standby:
      P refuses S.
  T8  S reseeded from P (--seed-from on an empty directory): caught up, in
      sync, and promoted it serves P's balances.
  T10 a standby directory with data and no history file does not start.
  T11 a standby that dropped a group itself forks; promoted, it seeds a
      new standby that catches up.
  T12 (with SNC_OLD_BUILD, a build before AFR-R-33) old and new nodes never
      replicate or seed to each other; a pair written by the old build is
      upgraded: the standby refuses to start, is reseeded, and serves the
      primary's balances.
Usage: test_afr_r33.py BUILD_DIR
"""
import glob
import os
import shutil
import signal
import socket
import struct
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402

BUILD = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "build")
af.BUILD = BUILD
GROUP_NEXT = 1


def crc32c(data):
    crc = 0xFFFFFFFF
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82F63B78 if crc & 1 else 0)
    return crc ^ 0xFFFFFFFF


def records(d):
    """[(path, offset, lsn, flags)] of stream 0's valid records, file order."""
    out = []
    for seg in sorted(glob.glob(f"{d}/wal/s000/*.wal")):
        b = open(seg, "rb").read()
        off = 4096
        while off + 56 <= len(b):
            crc, total, lsn, _t, flags = struct.unpack_from("<IIQHH", b, off)
            if total < 56 or total > len(b) - off:
                if any(b[off:(off // 4096 + 1) * 4096]):
                    break
                off = (off // 4096 + 1) * 4096
                continue
            if crc32c(b[off + 4:off + total]) != crc:
                break
            if _t != 6:  # flush frames take no LSN (AFR-D-02)
                out.append((seg, off, lsn, flags))
            off += total
    return out


def tear_closing_record(d):
    """Zeroes from the first sector boundary inside the last group's closing
    record (or from inside it, if it lies in one sector or only zeros follow
    the boundary) to the end of its 4 KiB block; returns the group's first LSN."""
    recs = records(d)
    i = max(k for k, r in enumerate(recs) if r[3] & GROUP_NEXT)
    seg, s2, _, _ = recs[i + 1]
    b = bytearray(open(seg, "rb").read())
    total, = struct.unpack_from("<I", b, s2 + 4)
    cut = s2 if s2 % 512 == 0 else (s2 // 512 + 1) * 512
    if cut >= s2 + total or not any(b[cut:s2 + total]):
        cut = s2 + 8  # no sector boundary inside it, or only zero bytes past the boundary
    end = (s2 // 4096 + 1) * 4096
    b[cut:end] = bytes(end - cut)
    open(seg, "wb").write(bytes(b))
    assert len(records(d)) == i + 1, "the tear left the closing record whole"
    return recs[i][2]


def kv(adm, verb):
    return dict(x.split("=", 1) for x in (af.ask(adm, verb, 3) or "").split() if "=" in x)


def pipelined(port, frames):
    """All frames in one write: one batch, one WAL flush."""
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.settimeout(5)
        s.sendall(b"".join(struct.pack("<IBBHIIQ16sQ", 48 + len(a), k, 0, 0, op, 0, i + 1, t, 0) + a
                           for i, (k, op, t, a) in enumerate(frames)))
        buf, out = b"", {}
        while len(out) < len(frames):
            while len(buf) >= 48 and len(buf) >= struct.unpack_from("<I", buf, 0)[0]:
                n, = struct.unpack_from("<I", buf, 0)
                out[struct.unpack_from("<Q", buf, 16)[0]] = struct.unpack_from("<H", buf, 6)[0]
                buf = buf[n:]
            if len(out) < len(frames):
                buf += s.recv(65536)
        return [out[i + 1] for i in range(len(frames))]


def bal(port, oid):
    st, _, _, body = fc.request(port, 1, fc.OP_GET_BALANCE, oid)
    assert st == 0, st
    return struct.unpack_from("<q", body, 0)[0]


def deposit(port, oid):
    return fc.request(port, 1, fc.OP_DEPOSIT, oid, struct.pack("<qQ", 1, 1))[0]


def space(d):
    """The space UUID in d's newest superblock copy: a standby joins its primary's (N1)."""
    best = None
    for name in ("superblock.a", "superblock.b"):
        try:
            b = open(f"{d}/{name}", "rb").read(40)
        except FileNotFoundError:
            continue
        if b[:8] == b"SNCSUPR1" and (best is None or b[16:24] > best[16:24]):
            best = b
    return best[24:40].hex()


def main():
    work = tempfile.mkdtemp(prefix="snc-r33py-")
    p_cli, p_adm, s_cli, s_adm, r_s, r_p, seed = af.free_ports(7)
    common = ["--objects", "4096", "--shards", "1"]
    pdir, sdir = f"{work}/p", f"{work}/s"
    procs = []
    lport = af.free_ports(1)[0]
    procs.append(af.Proc(witness_state.lease_authority(BUILD, str(lport), f"{work}/lease")))
    common += ["--leases", f"127.0.0.1:{lport}", "--lease-authority", witness_state.authority_id(BUILD, lport)]

    def start(args, adm):
        pr = af.Proc([f"{BUILD}/snc_server"] + args + common)
        procs.append(pr)
        assert af.wait_port(adm), pr.text()
        return pr

    def stop(pr, sig=signal.SIGTERM):
        pr.signal(sig)
        pr.p.wait(timeout=30)

    s_args = ["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir,
              "--standby", str(r_s), "--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r_p}"]
    p_args = ["--port", str(p_cli), "--admin-port", str(p_adm), "--data-dir", pdir,
              "--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r_s}", "--replica-timeout-ms", "300",
              "--seed-port", str(seed)]
    try:
        P = start(p_args, p_adm)
        s_args += ["--space-uuid", space(pdir)]
        S = start(s_args, s_adm)
        args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
        a, b, c = (fc.request(p_cli, 2, fc.ACCOUNT, b"\0" * 16, args)[2] for _ in range(3))
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S caught up")
        stop(S)
        st = pipelined(p_cli, [(1, fc.OP_DEPOSIT, c, struct.pack("<qQ", 1, 1)),
                               (1, fc.OP_TRANSFER, a, b + struct.pack("<qQ", 5, 1))])
        assert st == [0, 0], st
        stop(P)
        hole = tear_closing_record(pdir)
        P = start(p_args, p_adm)
        assert (bal(p_cli, a), bal(p_cli, b)) == (1000, 1000)
        assert deposit(p_cli, b) == 0
        s_last = max(r[2] for r in records(sdir))
        assert s_last < hole

        # T2, then T4: refused twice, nothing installed, never in sync.
        for rnd in ("T2", "T4"):
            if rnd == "T4":
                stop(P)
                P = start([x for x in p_args if x not in ("--replica-of", f"127.0.0.1:{r_s}")]
                          + ["--checkpoint-s", "1"], p_adm)
                fc.wait(lambda: deposit(p_cli, c) == 0 and not os.path.exists(f"{pdir}/wal/s000/0000000000000001.wal"),
                        "T4: a checkpoint reclaimed the hole's segment", 30)
                stop(P)
                for _ in range(2):
                    P = start(p_args, p_adm)
                    assert not any("new history" in l for l in P.lines)
                    stop(P)
                P = start(p_args, p_adm)
            n = len(P.lines)
            S = start(s_args, s_adm)
            fc.wait(lambda: any("another history" in l for l in S.lines)
                    or kv(p_adm, "STATUS").get("degraded") == "0", f"{rnd}: S refused or joined", 15)
            time.sleep(1.0)
            got = max(r[2] for r in records(sdir))
            assert got == s_last, f"{rnd}: S installed P's WAL across the dropped group (LSN {hole}): {s_last} -> {got}"
            assert kv(p_adm, "STATUS").get("degraded") == "1", f"{rnd}: P in sync with an unreseeded S"
            assert any("another history" in l for l in P.lines[n:]), P.text()
            if rnd == "T2":
                assert any(f"LSN {hole})" in l and "new history" in l for l in P.lines), P.text()
            assert deposit(p_cli, c) == 0
            stop(S)
            print(f"{rnd}: unreseeded S refused for its history; installed nothing; P stayed NOT READY")

        # T3: failback onto the unreseeded S, from copies of both directories.
        stop(P)
        shutil.copytree(pdir, f"{work}/p2")
        shutil.copytree(sdir, f"{work}/s2")
        S2 = start([f"{work}/s2" if x == sdir else x for x in s_args], s_adm)
        S2.signal(signal.SIGUSR1)
        fc.wait(lambda: kv(s_adm, "STATUS").get("role") == "p", "T3: S promoted")
        p_standby = [f"{work}/p2" if x == pdir else x for x in p_args
                     if x not in ("--replica-of", f"127.0.0.1:{r_s}", "--seed-port", str(seed))] + ["--standby", str(r_p)]
        P2 = start(p_standby, p_adm)
        fc.wait(lambda: any("another history" in l for l in P2.lines), "T3: P refuses S", 15)
        time.sleep(1.0)
        assert kv(s_adm, "STATUS").get("live") == "0", kv(s_adm, "STATUS")
        assert any("another history" in l for l in S2.lines), S2.text() + "\n----\n" + P2.text()
        stop(P2)
        stop(S2)
        print("T3: failback refused: the forked P will not follow the unreseeded S")
        P = start(p_args, p_adm)

        # T10: a standby directory holding data but no history file.
        os.unlink(f"{sdir}/history")
        S = af.Proc([f"{BUILD}/snc_server"] + s_args + common)
        procs.append(S)
        assert S.p.wait(timeout=30) != 0
        time.sleep(0.2)
        assert any("no history file" in l and "Reseed" in l for l in S.lines), S.text()
        print("T10: standby with data and no history file refuses to start")

        # T8: reseed, catch up, in sync, promoted S serves P's balances.
        shutil.rmtree(sdir)
        S = start(s_args + ["--seed-from", f"127.0.0.1:{seed}"], s_adm)
        assert deposit(p_cli, c) == 0
        fc.wait(lambda: kv(p_adm, "STATUS").get("degraded") == "0", "T8: P in sync with reseeded S", 30)
        assert deposit(p_cli, b) == 0
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "T8: S acked")
        want = (bal(p_cli, a), bal(p_cli, b), bal(p_cli, c))
        stop(P, signal.SIGKILL)
        S.signal(signal.SIGUSR1)
        fc.wait(lambda: kv(s_adm, "STATUS").get("role") == "p", "T8: S promoted")
        got = (bal(s_cli, a), bal(s_cli, b), bal(s_cli, c))
        assert got == want and got[:2] == (1000, 1002), (got, want)
        print(f"T8: reseeded S caught up, in sync, promoted serves a,b,c = {got}")
    finally:
        for pr in procs:
            pr.stop()
        shutil.rmtree(work, ignore_errors=True)


def t2(variant):
    work = tempfile.mkdtemp(prefix="snc-r33py2-")
    p_cli, p_adm, s_cli, s_adm, r_s, r_p = af.free_ports(6)
    common = ["--objects", "4096", "--shards", "1"]
    pdir, sdir = f"{work}/p", f"{work}/s"
    procs = []
    lport = af.free_ports(1)[0]
    procs.append(af.Proc(witness_state.lease_authority(BUILD, str(lport), f"{work}/lease")))
    common += ["--leases", f"127.0.0.1:{lport}", "--lease-authority", witness_state.authority_id(BUILD, lport)]

    def start(args, adm):
        pr = af.Proc([f"{BUILD}/snc_server"] + args + common)
        procs.append(pr)
        assert af.wait_port(adm), pr.text()
        return pr

    def stop(pr, sig=signal.SIGTERM):
        pr.signal(sig)
        pr.p.wait(timeout=30)

    s_args = ["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir,
              "--standby", str(r_s), "--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r_p}"]
    p_args = ["--port", str(p_cli), "--admin-port", str(p_adm), "--data-dir", pdir,
              "--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r_s}", "--replica-timeout-ms", "300"]
    try:
        P = start(p_args, p_adm)
        s_args += ["--space-uuid", space(pdir)]
        S = start(s_args, s_adm)
        args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
        a, b, c = (fc.request(p_cli, 2, fc.ACCOUNT, b"\0" * 16, args)[2] for _ in range(3))
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "S caught up")
        stop(S)
        st = pipelined(p_cli, [(1, fc.OP_DEPOSIT, c, struct.pack("<qQ", 1, 1)),
                               (1, fc.OP_TRANSFER, a, b + struct.pack("<qQ", 5, 1))])
        assert st == [0, 0], st
        stop(P)
        hole = tear_closing_record(pdir)
        P = start(p_args, p_adm)
        s_last = max(r[2] for r in records(sdir))
        S = start(s_args, s_adm)
        fc.wait(lambda: any("another history" in l for l in S.lines)
                or kv(p_adm, "STATUS").get("degraded") == "0", f"T2 {variant}: S refused or joined", 15)
        for _ in range({"alone": 0, "sync": 1, "heal": 2}[variant]):
            assert deposit(p_cli, b) == 0
        time.sleep(1.0)
        got = max(r[2] for r in records(sdir))
        assert got == s_last, f"T2 {variant}: S installed P's WAL across the dropped group (LSN {hole}): {s_last} -> {got}"
        assert kv(p_adm, "STATUS").get("degraded") == "1", f"T2 {variant}: P in sync with an unreseeded S"
        assert any("another history" in l for l in P.lines), P.text()
        stop(P, signal.SIGKILL)
        S.signal(signal.SIGUSR1)
        fc.wait(lambda: kv(s_adm, "STATUS").get("role") == "p", f"T2 {variant}: S promoted")
        assert (bal(s_cli, a), bal(s_cli, b)) == (1000, 1000), (bal(s_cli, a), bal(s_cli, b))
        print(f"T2 {variant}: unreseeded S refused, installed nothing; promoted it serves a=1000 b=1000")
    finally:
        for pr in procs:
            pr.stop()
        shutil.rmtree(work, ignore_errors=True)


def history_id(d):
    return open(f"{d}/history", "rb").read()[8:24]


def t11(catchup):
    work = tempfile.mkdtemp(prefix="snc-r33py11-")
    p_cli, p_adm, s_cli, s_adm, r_s, s2_cli, s2_adm, r_s2, seed = af.free_ports(9)
    common = ["--objects", "4096", "--shards", "1"]
    pdir, sdir, s2dir = f"{work}/p", f"{work}/s", f"{work}/s2"
    procs = []
    lport = af.free_ports(1)[0]
    procs.append(af.Proc(witness_state.lease_authority(BUILD, str(lport), f"{work}/lease")))
    common += ["--leases", f"127.0.0.1:{lport}", "--lease-authority", witness_state.authority_id(BUILD, lport)]

    def start(args, adm):
        pr = af.Proc([f"{BUILD}/snc_server"] + args + common)
        procs.append(pr)
        assert af.wait_port(adm), pr.text()
        return pr

    s_args = ["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir, "--standby", str(r_s),
              "--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r_s2}", "--replica-timeout-ms", "300", "--seed-port", str(seed)]
    try:
        P = start(["--port", str(p_cli), "--admin-port", str(p_adm), "--data-dir", pdir,
                   "--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r_s}", "--replica-timeout-ms", "300", "--debug-admin"], p_adm)
        s_args += ["--space-uuid", space(pdir)]
        S = start(s_args, s_adm)
        if catchup:
            # P goes on without S, so S takes all six records in one disk catch-up flush, in one 4 KiB block.
            S.signal(signal.SIGSTOP)
        args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
        a, b, c = (fc.request(p_cli, 2, fc.ACCOUNT, b"\0" * 16, args)[2] for _ in range(3))
        # Intended layout: one batch on P's stalled shard, one flush, one frame, so the group follows the deposit
        # in S's WAL block (tear_closing_record cuts its closing record).
        assert af.ask(p_adm, "DEBUG STALL 0 1000", 3) == "OK"
        fc.wait(lambda: int(kv(p_adm, "HEALTH").get("stall_ms", "0")) > 0, "T11: P's shard stalled")
        st = pipelined(p_cli, [(1, fc.OP_DEPOSIT, c, struct.pack("<qQ", 1, 1)),
                               (1, fc.OP_TRANSFER, a, b + struct.pack("<qQ", 5, 1))])
        assert st == [0, 0], st
        if catchup:
            S.signal(signal.SIGCONT)
        fc.wait(lambda: kv(p_adm, "STATUS").get("degraded") == "0"
                and kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "T11: S caught up")
        for pr in (P, S):
            pr.signal(signal.SIGTERM)
            pr.p.wait(timeout=30)
        hole = tear_closing_record(sdir)
        S = start(s_args, s_adm)
        assert any(f"LSN {hole})" in l and "this standby must be reseeded" in l for l in S.lines), S.text()
        S.signal(signal.SIGUSR1)
        fc.wait(lambda: kv(s_adm, "STATUS").get("role") == "p", "T11: S promoted")
        assert (bal(s_cli, a), bal(s_cli, b)) == (1000, 1000)
        start(["--port", str(s2_cli), "--admin-port", str(s2_adm), "--data-dir", s2dir, "--standby", str(r_s2),
               "--accept-acked-write-loss", "--replica-of", "127.0.0.1:1", "--seed-from", f"127.0.0.1:{seed}"], s2_adm)
        assert deposit(s_cli, b) == 0
        fc.wait(lambda: kv(s_adm, "STATUS").get("live") == "1"
                and kv(s_adm, "RESOURCES").get("wal_unacked") == "0", "T11: S2 seeded and caught up", 30)
        assert history_id(s2dir) == history_id(sdir) != history_id(pdir)
        print(f"T11{' catch-up' if catchup else ''}: a standby that dropped a group forked; promoted, it seeded a "
              "new standby that caught up")
    finally:
        for pr in procs:
            pr.stop()
        shutil.rmtree(work, ignore_errors=True)


def t12(old):
    work = tempfile.mkdtemp(prefix="snc-r33py12-")
    p_cli, p_adm, s_cli, s_adm, r_s, r_p, seed = af.free_ports(7)
    common = ["--objects", "4096", "--shards", "1"]
    pdir, sdir = f"{work}/p", f"{work}/s"
    procs = []
    lport = af.free_ports(1)[0]
    procs.append(af.Proc(witness_state.lease_authority(BUILD, str(lport), f"{work}/lease")))
    common += ["--leases", f"127.0.0.1:{lport}", "--lease-authority", witness_state.authority_id(BUILD, lport)]

    def start(build, args, adm, wait=True):
        # An old build names no lease authority (it has no such flags).
        pr = af.Proc([f"{build}/snc_server"] + args + (common if build == BUILD else common[:4]))
        procs.append(pr)
        if wait:
            assert af.wait_port(adm), pr.text()
        return pr

    def stop(pr):
        pr.signal(signal.SIGTERM)
        pr.p.wait(timeout=30)

    s_args = ["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir,
              "--standby", str(r_s), "--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r_p}"]
    p_args = ["--port", str(p_cli), "--admin-port", str(p_adm), "--data-dir", pdir,
              "--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r_s}", "--replica-timeout-ms", "300", "--seed-port", str(seed)]
    args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
    try:
        for pb, sb in ((BUILD, old), (old, BUILD)):
            P = start(pb, p_args, p_adm)
            S = start(sb, s_args + ["--space-uuid", space(pdir)], s_adm)
            a = fc.request(p_cli, 2, fc.ACCOUNT, b"\0" * 16, args)[2]
            assert deposit(p_cli, a) == 0
            time.sleep(1.0)
            assert kv(p_adm, "STATUS").get("degraded") == "1", f"{pb} primary in sync with {sb} standby"
            assert records(sdir) == [], f"{sb} standby installed WAL from {pb} primary"
            sd = f"{work}/seeded"
            sp = start(sb, ["--port", str(s_cli + 1), "--admin-port", str(s_adm + 1), "--data-dir", sd,
                            "--standby", str(r_s + 1), "--accept-acked-write-loss", "--replica-of", "127.0.0.1:1",
                            "--seed-from", f"127.0.0.1:{seed}"], s_adm + 1, wait=False)
            try:
                sp.p.wait(timeout=90)
            except Exception:
                raise AssertionError(f"{sb} standby still running after a seed from {pb} primary")
            assert sp.p.returncode != 0 and not glob.glob(f"{sd}/superblock.*"), sp.text()
            for pr in (S, P):
                stop(pr)
            for d in (pdir, sdir, sd):
                shutil.rmtree(d, ignore_errors=True)
        print("T12: old and new nodes refuse to replicate or seed to each other, both ways")

        P = start(old, p_args, p_adm)
        s_args += ["--space-uuid", space(pdir)]
        S = start(old, s_args, s_adm)
        a, b = (fc.request(p_cli, 2, fc.ACCOUNT, b"\0" * 16, args)[2] for _ in range(2))
        assert deposit(p_cli, b) == 0
        fc.wait(lambda: kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "T12: old pair in sync")
        stop(P)
        stop(S)
        if os.path.exists(f"{sdir}/history"):
            t12_upgrade_named(start, stop, P_args=p_args, s_args=s_args, p_adm=p_adm, s_adm=s_adm,
                              p_cli=p_cli, s_cli=s_cli, ids=(a, b))
            return
        P = start(BUILD, p_args, p_adm)
        assert any("no history file: new history" in l for l in P.lines), P.text()
        S = start(BUILD, s_args, s_adm, wait=False)
        assert S.p.wait(timeout=30) != 0
        time.sleep(0.2)
        assert any("no history file" in l and "Reseed" in l for l in S.lines), S.text()
        shutil.rmtree(sdir)
        S = start(BUILD, s_args + ["--seed-from", f"127.0.0.1:{seed}"], s_adm)
        assert deposit(p_cli, b) == 0
        fc.wait(lambda: kv(p_adm, "STATUS").get("degraded") == "0"
                and kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "T12: upgraded pair in sync", 30)
        want = (bal(p_cli, a), bal(p_cli, b))
        P.signal(signal.SIGKILL)
        P.p.wait(timeout=30)
        S.signal(signal.SIGUSR1)
        fc.wait(lambda: kv(s_adm, "STATUS").get("role") == "p", "T12: S promoted")
        assert (bal(s_cli, a), bal(s_cli, b)) == want == (1000, 1002), want
        print("T12: upgraded old pair: the standby refused to start, was reseeded, promoted serves the primary's balances")
    finally:
        for pr in procs:
            pr.stop()
        shutil.rmtree(work, ignore_errors=True)


def t12_upgrade_named(start, stop, P_args, s_args, p_adm, s_adm, p_cli, s_cli, ids):
    """An old pair that already keeps a history (AFR-R-33) but names no lease
    authority (L1-E), upgraded: the standby is not promoted until a primary
    naming its authority has met it; then it is."""
    S = start(BUILD, s_args, s_adm)
    assert af.ask(s_adm, "PROMOTE") == "OK"
    fc.wait(lambda: any("never verified its lease authority" in l for l in S.lines), "T12: promotion refused", 30)
    assert kv(s_adm, "STATUS").get("role") == "s"
    P = start(BUILD, P_args, p_adm)
    fc.wait(lambda: kv(p_adm, "STATUS").get("degraded") == "0"
            and kv(p_adm, "RESOURCES").get("wal_unacked") == "0", "T12: upgraded pair in sync", 30)
    want = [bal(p_cli, x) for x in ids]
    P.signal(signal.SIGKILL)
    P.p.wait(timeout=30)
    S.signal(signal.SIGUSR1)
    fc.wait(lambda: kv(s_adm, "STATUS").get("role") == "p", "T12: S promoted")
    assert [bal(s_cli, x) for x in ids] == want, want
    print("T12: upgraded pair (old build kept a history): the standby, not yet verified, refused promotion; "
          "once its primary met it, promoted, it serves the primary's balances")


if __name__ == "__main__":
    main()
    for v in ("alone", "sync", "heal"):
        t2(v)
    t11(False)
    t11(True)
    if os.environ.get("SNC_OLD_BUILD"):
        t12(os.environ["SNC_OLD_BUILD"])
    else:
        print("T12: skipped (set SNC_OLD_BUILD to a build before AFR-R-33)")
    print("test_afr_r33.py: OK")
