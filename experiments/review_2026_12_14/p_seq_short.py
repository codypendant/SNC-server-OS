# kReqSequenced with an args body shorter than the 16-byte SeqPrefix.
import sys, struct; sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import *
srv = Server(shards=1, tag="sqs")
try:
    a = req(srv.port, hdr(CREATE, ACCOUNT, account_args(b"s")))["id"]
    for n in (0, 8, 15):
        r = req(srv.port, hdr(EXEC, OP_GET_BALANCE, b"\x01" * n, target=a, flags=SEQ))
        print("SEQ flag, args", n, "-> status", r["status"], "flags", r["flags"])
    r = req(srv.port, hdr(CREATE, ACCOUNT, b"\x01" * 8, flags=SEQ)); print("SEQ CREATE 8 bytes ->", r["status"])
finally:
    srv.stop()
