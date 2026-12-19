#!/usr/bin/env python3
"""AFR-R-33 end to end: does a torn same-shard transfer reach a real standby,
and does a promotion serve it? Real snc_server processes, one shard.

  1. Standby S and sync primary P (--replica-timeout-ms 300, no witness).
     Accounts a and b (1000 each) are created and acknowledged by S.
  2. S is stopped (SIGTERM). A transfer a->b of 5 runs on P alone after the
     degrade: one atomic group, credit of b (kRecGroupNext) then debit of a.
  3. P is stopped (SIGTERM) and the group's closing record is torn on disk:
     the 512-byte sectors from the first sector boundary inside the closing
     record to the end of its 4 KiB block are zeroed, as if those sectors of
     the flush never reached the media. (Injected; a real power cut was not
     run: the container has no device-mapper.)
  4. P restarts (S still down). Variant "later": one deposit of 1 to b runs
     on P, so a later record follows the torn group. Variant "alone": none.
  5. S restarts with its old directory and catches up from P's disk.
     Variant "sync": the deposit runs only now, with S live and in sync, and
     is acknowledged after S acknowledged it. Variant "heal": as "sync",
     plus a second deposit to b (does b's next full image repair S?).
     Variant "reconnect": as "later", then S is restarted once more and
     reconnects already holding P's final LSN (Codex finding R33-A, case 3).
     Variant "codex6": as "later", then P checkpoints past the hole (the
     segment holding it is reclaimed) and the unreseeded S rejoins
     (Codex finding R33-B).
  6. Balances are read on P; then P is killed, S promoted with SIGUSR1, and
     balances read on S. Then S is restarted from its own disk (recovery)
     and read again.
  7. Variants "later" and "sync": failback. P comes back as a standby of S and the
     handshake's tail check is observed; then S is killed, P promoted, read.

Prints facts only; exits 0 whatever it finds. Usage: standby_divergence.py BUILD_DIR
"""
import glob
import os
import re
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
GROUP_NEXT = 1
TYPES = {1: "CREATE", 2: "UPDATE", 3: "DELETE"}


def wal_records(d):
    """[(segment, offset, lsn, flags, rec_type, id, valid)] of stream 0, in file order."""
    out = []
    for seg in sorted(glob.glob(f"{d}/wal/s000/*.wal")):
        b = open(seg, "rb").read()
        off = 4096
        while off + 56 <= len(b):
            crc, total, lsn, rtype, flags, _tid = struct.unpack_from("<IIQHHI", b, off)
            if total < 56 or total > len(b) - off:
                if any(b[off:(off // 4096 + 1) * 4096]):
                    out.append((os.path.basename(seg), off, None, None, None, None, False))
                    break
                off = (off // 4096 + 1) * 4096
                continue
            ok = crc32c(b[off + 4:off + total]) == crc
            out.append((os.path.basename(seg), off, lsn, flags, rtype, b[off + 24:off + 40], ok))
            if not ok:
                break
            off += total
    return out


def crc32c(data, crc=0xFFFFFFFF):
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82F63B78 if crc & 1 else 0)
    return crc ^ 0xFFFFFFFF




def show(label, d, names):
    print(f"  WAL of {label}:")
    for seg, off, lsn, flags, rtype, oid, ok in wal_records(d):
        if lsn is None:
            print(f"    {seg} @{off}: torn bytes")
            continue
        who = names.get(oid, "?")
        print(f"    {seg} @{off}: lsn {lsn} {TYPES.get(rtype, rtype)} {who} flags {flags}"
              f"{'' if ok else ' CRC BAD'}")


def record_crc(d, lsn):
    """crc32c field of the valid record with this LSN on d's disk (the last one found), or None."""
    found = None
    for seg, off, l, _f, _t, _id, ok in wal_records(d):
        if l == lsn and ok:
            found = struct.unpack_from("<I", open(f"{d}/wal/s000/{seg}", "rb").read(off + 4), off)[0]
    return found


def holes(d):
    """LSNs of incomplete groups on d's disk: a flagged record that ends its
    segment's valid records (what scan_stream discards)."""
    out, last = [], {}
    for seg, off, l, f, _t, _id, ok in wal_records(d):
        if l is not None and ok:
            last[seg] = (l, f)
    return sorted(l for l, f in last.values() if f & GROUP_NEXT)


def tear_closing_record(d):
    """Zero from the first 512-byte boundary inside the last group's closing
    record (or its start, if aligned) to the end of its block."""
    recs = [r for r in wal_records(d) if r[2] is not None]
    idx = max(i for i, r in enumerate(recs) if r[3] & GROUP_NEXT)
    first, closing = recs[idx], recs[idx + 1]
    seg = f"{d}/wal/s000/{closing[0]}"
    b = bytearray(open(seg, "rb").read())
    s2 = closing[1]
    total, = struct.unpack_from("<I", b, s2 + 4)
    e2 = s2 + total
    cut = s2 if s2 % 512 == 0 else (s2 // 512 + 1) * 512
    assert cut < e2, "closing record lies inside one sector with the group's first record"
    end = (s2 // 4096 + 1) * 4096
    b[cut:end] = bytes(end - cut)
    open(seg, "wb").write(bytes(b))
    return first[2], closing[2], cut - s2, total


def resources(adm):
    return dict(x.split("=", 1) for x in (af.ask(adm, "RESOURCES", 3) or "").split() if "=" in x)


def status(adm):
    return dict(x.split("=", 1) for x in (af.ask(adm, "STATUS", 3) or "").split() if "=" in x)


def pipelined(port, frames, timeout=5):
    """Sends all frames in one write, so the shard runs them in one batch
    and one WAL flush; returns their statuses in order."""
    with __import__("socket").create_connection(("127.0.0.1", port), timeout) as s:
        s.settimeout(timeout)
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
    return struct.unpack_from("<q", body, 0)[0] if st == 0 else f"status {st}"


def run(variant):
    print(f"=== variant {variant} ===")
    work = tempfile.mkdtemp(prefix="snc-r33-")
    p_cli, p_adm, s_cli, s_adm, r_s, r_p, lport = af.free_ports(7)
    common = ["--objects", "4096", "--shards", "1", "--leases", f"127.0.0.1:{lport}"]
    pdir, sdir = f"{work}/p", f"{work}/s"
    procs = []

    def start(args, adm):
        pr = af.Proc([f"{BUILD}/snc_server"] + args + common)
        procs.append(pr)
        assert af.wait_port(adm), pr.text()
        return pr

    def stop(pr, sig=signal.SIGTERM):
        pr.signal(sig)
        pr.p.wait(timeout=30)

    s_args = ["--port", str(s_cli), "--admin-port", str(s_adm), "--data-dir", sdir, "--standby", str(r_s),
              "--replica-of", f"127.0.0.1:{r_p}"]
    p_args = ["--port", str(p_cli), "--admin-port", str(p_adm), "--data-dir", pdir,
              "--replica-of", f"127.0.0.1:{r_s}", "--replica-timeout-ms", "300"]
    try:
        procs.append(af.Proc(witness_state.lease_authority(BUILD, str(lport), f"{work}/lease")))
        assert af.wait_port(lport)
        common += ["--lease-authority", witness_state.authority_id(BUILD, lport)]
        P = start(p_args, p_adm)
        s_args += ["--space-uuid", re.search(r"uuid=(\w+)", af.ask(p_adm, "HEALTH") or "")[1]]  # N1
        S = start(s_args, s_adm)
        args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
        st_a, _, a, _ = fc.request(p_cli, 2, fc.ACCOUNT, b"\0" * 16, args)
        st_b, _, b, _ = fc.request(p_cli, 2, fc.ACCOUNT, b"\0" * 16, args)
        st_c, _, c, _ = fc.request(p_cli, 2, fc.ACCOUNT, b"\0" * 16, args)
        assert st_a == 0 and st_b == 0 and st_c == 0
        names = {a: "a", b: "b", c: "c"}
        fc.wait(lambda: resources(p_adm).get("wal_unacked") == "0", "standby caught up")
        stop(S)
        # A deposit to the bystander c in the same flush puts the transfer's
        # closing record at a 512-byte sector boundary, where a power cut can
        # separate it from the group's first record.
        st = pipelined(p_cli, [(1, fc.OP_DEPOSIT, c, struct.pack("<qQ", 1, 1)),
                               (1, fc.OP_TRANSFER, a, b + struct.pack("<qQ", 5, 1))])
        print(f"  deposit c +1 and transfer a->b 5 in one flush on P alone: statuses {st}; "
              f"P reads a={bal(p_cli, a)} b={bal(p_cli, b)}")
        stop(P)
        show("P before the tear", pdir, names)
        g1, g2, kept, total = tear_closing_record(pdir)
        print(f"  tore the closing record LSN {g2} of the group starting at LSN {g1} "
              f"(kept {kept} of its {total} bytes, zeroed to block end)")
        show("P after the tear", pdir, names)

        P = start(p_args + (["--checkpoint-s", "1"] if variant == "codex6" else []), p_adm)
        print(f"  P restarted: a={bal(p_cli, a)} b={bal(p_cli, b)}")
        if variant in ("later", "reconnect", "codex6"):
            st = fc.request(p_cli, 1, fc.OP_DEPOSIT, b, struct.pack("<qQ", 1, 1))[0]
            print(f"  deposit 1 to b on P: status {st}")
        show("P before S rejoins", pdir, names)

        S = start(s_args, s_adm)
        fc.wait(lambda: resources(p_adm).get("wal_unacked") == "0", "standby caught up again")
        time.sleep(0.5)
        if variant in ("sync", "heal"):
            fc.wait(lambda: status(p_adm).get("degraded") == "0", "P in sync with S", 15)
            st = fc.request(p_cli, 1, fc.OP_DEPOSIT, b, struct.pack("<qQ", 1, 1))[0]
            on_s = [r[2] for r in wal_records(sdir) if r[2] is not None and r[6]]
            print(f"  read S's WAL the moment P answered the deposit: last LSN on S's disk {max(on_s)}")
            if variant == "heal":
                st2 = fc.request(p_cli, 1, fc.OP_DEPOSIT, b, struct.pack("<qQ", 1, 1))[0]
                print(f"  a second deposit 1 to b on P: status {st2}")
            fc.wait(lambda: resources(p_adm).get("wal_unacked") == "0", "S acked the deposit")
            print(f"  deposit 1 to b on P with S live and in sync: status {st}; "
                  f"P degraded={status(p_adm).get('degraded')} wal_unacked={resources(p_adm).get('wal_unacked')}")
        pa, pb = bal(p_cli, a), bal(p_cli, b)
        diverged = [l for l in P.lines if "reseed" in l or "has records" in l]
        print(f"  S rejoined; P says: {diverged or 'nothing about divergence'}")
        show("S after catch-up", sdir, names)
        print(f"  P serves: a={pa} b={pb} total={pa + pb if isinstance(pb, int) else '?'}")
        if variant == "codex6":
            # Codex R33-B: P (running with --checkpoint-s 1 since the restart
            # after the tear) keeps WAL only from what S acknowledged, so once
            # S has caught up past the hole a checkpoint reclaims the segment
            # holding it. S is stopped, P restarts (recovery finds no hole),
            # and the unreseeded S comes back.
            stop(S)
            for _ in range(3):
                fc.request(p_cli, 1, fc.OP_DEPOSIT, c, struct.pack("<qQ", 1, 1))
            fc.wait(lambda: not os.path.exists(f"{pdir}/wal/s000/0000000000000001.wal"),
                    "checkpoint reclaimed the segment holding the hole", 30)
            stop(P)
            print(f"  S stopped; P checkpointed past the hole: segments "
                  f"{sorted(os.path.basename(f) for f in glob.glob(f'{pdir}/wal/s000/*.wal'))}, "
                  f"incomplete groups on P's disk {holes(pdir)}; on S's disk LSN 5 flag + LSN 6")
            P = start(p_args + ["--checkpoint-s", "1"], p_adm)
            n_lines = len(P.lines)
            last_s = max(r[2] for r in wal_records(sdir) if r[2] is not None and r[6])
            crc_p, crc_s = record_crc(pdir, last_s), record_crc(sdir, last_s)
            S = start(s_args, s_adm)
            st = fc.request(p_cli, 1, fc.OP_DEPOSIT, c, struct.pack("<qQ", 1, 1))[0]
            try:
                fc.wait(lambda: resources(p_adm).get("wal_unacked") == "0", "S acked after rejoining", 15)
                joined = True
            except AssertionError:
                joined = False
            time.sleep(0.5)
            said = [l for l in P.lines[n_lines:] if "snc:" in l and "shard" in l]
            print(f"  P restarted (recovery finds no hole); unreseeded S rejoined at LSN {last_s + 1} "
                  f"(crc of LSN {last_s} before it connected: P {crc_p:#010x}, S {crc_s:#010x}); "
                  f"deposit to c: status {st}; S caught up and acked: {joined}; P says: {said or 'nothing'}")
            pa, pb = bal(p_cli, a), bal(p_cli, b)
            print(f"  P serves: a={pa} b={pb} total={pa + pb}")
        if variant == "reconnect":
            # Codex R33-A case 3: a standby that already holds the primary's
            # final LSN reconnects; only the tail record is compared.
            stop(S)
            last = max(r[2] for r in wal_records(pdir) if r[2] is not None and r[6])
            print(f"  S stopped; final LSN {last}: crc on P {record_crc(pdir, last):#010x}, "
                  f"on S {record_crc(sdir, last):#010x}; LSN {last - 1} on P is the dropped group's record")
            n_lines = len(P.lines)
            S = start(s_args, s_adm)
            st = fc.request(p_cli, 1, fc.OP_DEPOSIT, c, struct.pack("<qQ", 1, 1))[0]
            fc.wait(lambda: resources(p_adm).get("wal_unacked") == "0", "S acked after reconnecting")
            time.sleep(0.5)
            said = [l for l in P.lines[n_lines:] if "reseed" in l or "has records" in l or "regress" in l
                    or "came back" in l]
            print(f"  S reconnected at LSN {last + 1}; deposit to c on P: status {st}, acked by S; "
                  f"P says: {said or 'nothing'}")

        stop(P, signal.SIGKILL)
        S.signal(signal.SIGUSR1)
        fc.wait(lambda: status(s_adm).get("role") == "p", "S promoted")
        sa, sb_ = bal(s_cli, a), bal(s_cli, b)
        print(f"  S promoted (in place) serves: a={sa} b={sb_} total={sa + sb_}")

        stop(S)
        s_args_p = [x for x in s_args]
        i = s_args_p.index("--standby")
        del s_args_p[i:i + 2]
        S = start(s_args_p, s_adm)
        ra, rb = bal(s_cli, a), bal(s_cli, b)
        print(f"  S restarted from its own disk serves: a={ra} b={rb} total={ra + rb}")

        if variant in ("later", "sync"):
            p_standby = [x for x in p_args if x != "--replica-timeout-ms" and x != "300"]
            i = p_standby.index("--replica-of")
            del p_standby[i:i + 2]
            P = start(p_standby + ["--standby", str(r_p)], p_adm)
            try:
                fc.wait(lambda: resources(s_adm).get("wal_unacked") == "0", "P caught up as standby", 15)
                ok = True
            except AssertionError:
                ok = False
            time.sleep(0.5)
            msgs = [l for l in S.lines if "reseed" in l or "has records" in l or "refused" in l]
            print(f"  failback: P rejoined as S's standby, caught up: {ok}; S says: {msgs or 'nothing'}")
            stop(S, signal.SIGKILL)
            P.signal(signal.SIGUSR1)
            try:
                fc.wait(lambda: status(p_adm).get("role") in ("p", "n"), "P promoted", 15)
            except AssertionError:
                print(f"  P not promoted: STATUS {af.ask(p_adm, 'STATUS')}")
                print("\n".join("    P: " + l for l in P.lines[-15:]))
                return
            fa, fb = bal(p_cli, a), bal(p_cli, b)
            print(f"  P promoted back serves: a={fa} b={fb} total={fa + fb}")
    finally:
        for pr in procs:
            pr.stop()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    for v in (sys.argv[2:] or ["alone", "later", "sync", "heal"]):
        run(v)
