# Deleting a System.Session object over the wire breaks exactly-once retry.
import sys, struct; sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import *
srv = Server(shards=1, tag="sess")
try:
    P = srv.port
    r = req(P, hdr(CREATE, ACCOUNT, account_args(b"a@x")))
    acct = r["id"]; print("create", r["status"])
    cid = 0x1234567
    dep = struct.pack("<QQ", cid, 1) + struct.pack("<qQ", 100, 1)
    r1 = req(P, hdr(EXEC, OP_DEPOSIT, dep, target=acct, flags=SEQ)); print("seq deposit", r1["status"], r1["flags"], struct.unpack("<qQ", r1["body"]))
    r2 = req(P, hdr(EXEC, OP_DEPOSIT, dep, target=acct, flags=SEQ)); print("resend (expect replayed flag 4)", r2["status"], r2["flags"], struct.unpack("<qQ", r2["body"]) if r2["body"] else None)
    ri = req(P, hdr(INDEX, 0x80000001, struct.pack("<II", 10, 0) + struct.pack("<Q", cid)))
    print("INDEX sessions", ri["status"], len(ri["body"]) // 16)
    sess = ri["body"][:16]
    rd = req(P, hdr(DELETE, 0, target=sess)); print("DELETE session", rd["status"])
    r3 = req(P, hdr(EXEC, OP_DEPOSIT, dep, target=acct, flags=SEQ)); print("resend after delete", r3["status"], r3["flags"], struct.unpack("<qQ", r3["body"]) if r3["body"] else None)
    rb = req(P, hdr(EXEC, OP_GET_BALANCE, target=acct)); print("balance", struct.unpack("<qQ", rb["body"]))
    # slot state index too
    rs = req(P, hdr(INDEX, 0x80000002, struct.pack("<II", 10, 0) + struct.pack("<H", 0))); print("INDEX slotstate", rs["status"], len(rs["body"]))
    # restart: is it durable?
    srv.stop(keep=True); srv.start()
    rb = req(P, hdr(EXEC, OP_GET_BALANCE, target=acct)); print("balance after restart", struct.unpack("<qQ", rb["body"]))
    print("alive", srv.alive())
finally:
    srv.stop()
