#!/usr/bin/env python3
"""A client deletes its own Session object, then resends a sequenced
deposit: does it apply twice, and does that survive a restart?

Usage: repro_session.py BUILD_DIR"""
import os, shutil, socket, struct, subprocess, sys, tempfile, time
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests"))
import test_fail_closed as fc  # noqa: E402

BUILD = sys.argv[1]
EXEC, CREATE, DELETE, INDEX = 1, 2, 3, 6
SESSION_INDEX = 0x80000001


def req(port, kind, op, target=b"\0" * 16, args=b"", flags=0):
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, 1, target, 0) + args)
        buf = b""
        while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf)[0]:
            c = s.recv(65536)
            if not c:
                raise RuntimeError("closed")
            buf += c
        n, _, rflags, st = struct.unpack_from("<IBBH", buf)
        return st, rflags, buf[24:40], buf[48:n]


def neighbours_of_type(port, oid, span=64):
    """IDs are (lease, seq): objects next to a known one answer an account
    op E_TYPE_MISMATCH when they exist with another type."""
    hi, lo = struct.unpack("<QQ", oid)
    out = []
    for seq in range(max(1, lo - span), lo + span):
        t = struct.pack("<QQ", hi, seq)
        if t != oid and req(port, EXEC, fc.OP_GET_BALANCE, t)[0] == 2:
            out.append(t)
    return out


def up(port, acct):
    try:
        return fc.balance(port, acct)[0] == 0
    except OSError:
        return False


def main():
    work = tempfile.mkdtemp(prefix="snc-sysobj-")
    port, admin = fc.free_ports(2, span=2)
    args = [f"{BUILD}/snc_server", "--shards", "1", "--objects", "1000", "--data-dir", f"{work}/d",
            "--port", str(port), "--admin-port", str(admin)]
    log = open(f"{work}/log", "a")
    p = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
    try:
        fc.wait(lambda: fc.ask(admin, "PING", 1) is not None, "up")
        time.sleep(0.3)
        acct = fc.create_here(port)
        oid = fc.oid_bytes(acct)
        cid, seq = 0x5eed, 1
        dep = struct.pack("<QQ", cid, seq) + struct.pack("<qQ", 100, 1)
        st, fl, _, _ = req(port, EXEC, fc.OP_DEPOSIT, oid, dep, flags=4)
        print("deposit seq1:", st, "replayed" if fl & 4 else "")
        st, fl, _, _ = req(port, EXEC, fc.OP_DEPOSIT, oid, dep, flags=4)
        print("resend seq1 before delete:", st, "replayed" if fl & 4 else "", "balance", fc.balance(port, acct))
        st, _, _, body = req(port, INDEX, SESSION_INDEX, args=struct.pack("<II", 16, 0) + struct.pack("<Q", cid))
        sids = [body[i:i + 16] for i in range(0, len(body), 16)]
        print("INDEX session lookup:", st, len(sids), "id(s)")
        guessed = neighbours_of_type(port, oid)
        print("guessed from the account's ID (lease, seq):", len(guessed), "system object(s)", guessed == sids)
        sids = sids or guessed
        st, _, _, _ = req(port, DELETE, 0, sids[0])
        print("client DELETE of session object:", st)
        st, fl, _, _ = req(port, EXEC, fc.OP_DEPOSIT, oid, dep, flags=4)
        print("resend seq1 after delete:", st, "replayed" if fl & 4 else "", "balance", fc.balance(port, acct))
        p.kill(); p.wait()
        p = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
        fc.wait(lambda: fc.ask(admin, "PING", 1) is not None, "restarted")
        fc.wait(lambda: up(port, acct), "serving")
        print("after SIGKILL + restart: balance", fc.balance(port, acct))
    finally:
        p.kill(); p.wait()
        shutil.rmtree(work)


if __name__ == "__main__":
    main()
