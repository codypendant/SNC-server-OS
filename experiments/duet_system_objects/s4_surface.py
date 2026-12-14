"""S4: every client-port request kind (include/snc/wire.h: EXEC, CREATE,
DELETE, TOPOLOGY, CLUSTER, INDEX) aimed at the runtime's reserved types
(System.Session type 1, System.SlotState type 2) and their indexes
(0x80000001, 0x80000002). One node, one shard. TOPOLOGY and CLUSTER take no
target and are not listed. Prints one SURFACE line per probe."""
import os, sys, struct, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from duetlib import *

def line(what, st, note=""):
    print(f"SURFACE {what}: {sname(st)}{' ' + note if note else ''}", flush=True)

srv = Server(shards=1, tag="s4")
try:
    P = srv.port
    acct = req(P, hdr(CREATE, ACCOUNT, account_args(b"s4@duet")))["id"]
    CID = 0x5EED0004
    seq_deposit(P, acct, CID, 1, 100)
    sess = predicted_next_id(acct)  # minted by the first sequenced request
    st, ids = index_ids(P, 0x80000001, struct.pack("<Q", CID))
    line("INDEX 0x80000001 (System.Session by client_id)", st,
         f"returned {len(ids)} id(s); equals the predicted session ID {sess.hex()}: {ids[:1] == [sess]}")
    st, ids2 = index_ids(P, 0x80000002, struct.pack("<H", 0))
    line("INDEX 0x80000002 (System.SlotState by slot), unclustered node", st, f"returned {len(ids2)} id(s)")
    st, _ = index_ids(P, 0x80000003, struct.pack("<H", 0))
    line("INDEX 0x80000003 (no such index)", st)
    for t in (1, 2):
        line(f"CREATE type {t}, no args", req(P, hdr(CREATE, t, b""))["status"])
        line(f"CREATE type {t}, 48-byte args", req(P, hdr(CREATE, t, b"\0" * 48))["status"])
        line(f"CREATE type {t}, sequenced, no args", req(P, hdr(CREATE, t, struct.pack("<QQ", 9, t), flags=SEQ))["status"])
        line(f"CREATE type {t} near the session (create_near)", req(P, hdr(CREATE, t, b"", target=sess))["status"])
    for op, nm in ((1, "System.Session.create"), (2, "System.SlotState.create"), (1002, "Account.get"),
                   (1003, "Account.deposit"), (1009, "Account.xfer_credit (follow-up op)")):
        line(f"EXEC op {op} ({nm}) on the session object", req(P, hdr(EXEC, op, b"", target=sess))["status"])
    r = req(P, hdr(CREATE, ACCOUNT, account_args(b"s4b@duet"), target=sess))
    line("CREATE Account near the session (create_near)", r["status"], f"id={r['id'].hex()} (an ordinary account in the session's slot)")
    b0 = balance(P, acct)
    r = req(P, hdr(EXEC, 1008, sess + struct.pack("<qQ", 50, 0), target=acct))
    line("EXEC Account.transfer 50 to the session's ID", r["status"], f"balance {b0} -> {struct.unpack('<qQ', r['body'])[0] if r['body'] else '?'}")
    time.sleep(1.0)
    line("  ... after the follow-up settles", 0, f"balance {balance(P, acct)} (the credit bounced: the target is not an account)")
    r = req(P, hdr(DELETE, 0, target=sess, ev=99))
    line("DELETE the session with a wrong expected_version", r["status"])
    r = req(P, hdr(DELETE, 0, target=sess))
    line("DELETE the session", r["status"])
    other = req(P, hdr(CREATE, ACCOUNT, zero_account_args(b"s4c@duet")))["id"]
    line("DELETE an ordinary account (negative control: must stay allowed)", req(P, hdr(DELETE, 0, target=other))["status"])
    srv.crash(); srv.start()
    r = req(P, hdr(EXEC, 1002, b"", target=sess))
    line("the session object after SIGKILL + restart (EXEC Account.get on it)", r["status"],
         "E_NOT_FOUND: deleted, and the delete is durable; E_TYPE_MISMATCH: it still exists")
finally:
    srv.stop()
