#!/usr/bin/env python3
"""What a repeated numbered request gets after its object's slot moved to another group (AFR-G-26).

A client opens a session at the old owner, deposits 100 with it, and treats the answer as lost. The slot moves.
Usage: session_after_move.py BUILD_DIR"""
import os
import struct
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../../tests"))
import socket  # noqa: E402
import test_fail_closed as fc  # noqa: E402

NAMES = {**fc.STATUS, 0: "OK"}


def call(port, kind, op, target=b"\0" * 16, args=b"", flags=0):
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.settimeout(5)
        s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, 1, target, 0) + args)
        buf = b""
        while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf)[0]:
            buf += s.recv(65536) or sys.exit("closed")
    _, _, fl, st = struct.unpack_from("<IBBH", buf)
    return st, bool(fl & 4), buf[24:40]


with tempfile.TemporaryDirectory(prefix="snc-s5-") as work:
    c = fc.Cluster(work)
    try:
        ids, slot = c.create(1, 1, in_slot=1)
        x = fc.oid_bytes(ids[0])
        start = fc.balance(c.client[1], ids[0])[1]
        old, new = (c.client[k] + slot % 2 for k in (1, 3))  # the shard that owns the slot, at either group
        sess, other = call(old, 7, 0)[2], call(new, 7, 0)[2]

        def deposit(port, session, seq):
            st, replayed, _ = call(port, 1, fc.OP_DEPOSIT, x, session + struct.pack("<Q", seq) +
                                   struct.pack("<qQ", 100, 1), 4)
            return f"{NAMES.get(st, st)}{' (repeated answer)' if replayed else ''}"

        def balance(port):
            return fc.balance(port, ids[0])[1] - start
        print("the deposit, request 1, answer lost:       ", deposit(old, sess, 1))
        assert c.ctl("move", slot, 1)[0] == "DONE"
        for what, port, s, n in (("request 1 again, at the old owner", old, sess, 1),
                                 ("request 2 (never seen), at the old owner", old, sess, 2),
                                 ("request 1 again, at the new owner", new, sess, 1),
                                 ("as request 1 of a session at the new owner", new, other, 1)):
            r = deposit(port, s, n)
            print(f"{what + ':':44}{r}, deposits held {balance(new) // 100}")
        assert c.ctl("move", slot, 0)[0] == "DONE"
        print(f"{'moved back, request 1 again:':44}{deposit(old, sess, 1)}, deposits held {balance(old) // 100}")
    finally:
        c.stop()
