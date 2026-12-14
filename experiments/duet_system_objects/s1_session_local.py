"""S1: a client deletes its own System.Session, then resends an applied
sequenced deposit. One node, one shard, WAL on (default DURABLE).

Guarantee at risk: AFR-G-21 (a sequenced mutation is applied at most once
while its session is ACTIVE) and AFR-G-22 (a server MUST NOT run a sequenced
mutation whose session it cannot prove ACTIVE).

Cases (each on a fresh data directory):
  control      no delete: the resend must be answered as a replay.
  index        session ID found by INDEX 0x80000001, DELETE, resend, SIGKILL, restart (WAL replay).
  checkpoint   as index, with --checkpoint-s 1 and a wait so a checkpoint
               covers the delete before the SIGKILL.
  predicted    no INDEX: the session ID is predicted as the next ID minted
               after the account (sequential minting), then DELETE.
On a build that refuses INDEX on the reserved indexes, every case deletes
the predicted ID.
Prints RESULT lines; exit 0 always (the lines are the evidence)."""
import os, sys, struct, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from duetlib import *

CID = 0x5EED0001

def case(name):
    extra = ["--checkpoint-s", "1"] if name == "checkpoint" else []
    srv = Server(shards=1, extra=extra, tag=f"s1{name}")
    try:
        P = srv.port
        r = req(P, hdr(CREATE, ACCOUNT, account_args(b"s1@duet")))
        acct = r["id"]
        print(f"[{name}] create account {sname(r['status'])} id={acct.hex()} balance={balance(P, acct)}")
        r1 = seq_deposit(P, acct, CID, 1, 100)
        print(f"[{name}] seq=1 deposit 100: {sname(r1['status'])} replayed={bool(r1['flags'] & REPLAYED)} balance={balance(P, acct)}")
        st, ids = index_ids(P, 0x80000001, struct.pack("<Q", CID))
        print(f"[{name}] INDEX 0x80000001 key=client_id: {sname(st)} ids={[i.hex() for i in ids]}")
        sess = ids[0] if ids else None
        pred = predicted_next_id(acct)
        print(f"[{name}] predicted session id {pred.hex()} (next mint after the account); equals INDEX result: {sess == pred}")
        if name != "control":
            # When INDEX refuses (the PoC build), the predicted ID is used, so
            # the DELETE guard is tested on its own.
            target = pred if (name == "predicted" or sess is None) else sess
            d = req(P, hdr(DELETE, 0, target=target))
            print(f"[{name}] DELETE {target.hex()}: {sname(d['status'])}")
            st2, ids2 = index_ids(P, 0x80000001, struct.pack("<Q", CID))
            print(f"[{name}] INDEX after delete: {sname(st2)} ids={[i.hex() for i in ids2]}")
        r2 = seq_deposit(P, acct, CID, 1, 100)
        b_before = balance(P, acct)
        print(f"[{name}] resend seq=1: {sname(r2['status'])} replayed={bool(r2['flags'] & REPLAYED)} balance={b_before}")
        if name == "checkpoint":
            time.sleep(2.5)
            ck = [l for l in srv.text().splitlines() if "checkpoint" in l.lower()]
            print(f"[{name}] server log lines naming a checkpoint before the SIGKILL: {ck[-3:]}")
            print(f"[{name}] data dir: {sorted(os.listdir(srv.dir))}")
        srv.crash(); srv.start()
        b_after = balance(P, acct)
        print(f"[{name}] after SIGKILL + restart: balance={b_after}")
        r3 = seq_deposit(P, acct, CID, 1, 100)
        print(f"[{name}] resend seq=1 after restart: {sname(r3['status'])} replayed={bool(r3['flags'] & REPLAYED)} balance={balance(P, acct)}")
        ok = b_before == 1100 and b_after == 1100 and bool(r2["flags"] & REPLAYED)
        verdict(f"S1.{name}", "deposit applied once: balance 1100, resend answered replayed",
                f"balance {b_before} before restart, {b_after} after; resend {sname(r2['status'])} replayed={bool(r2['flags'] & REPLAYED)}", ok)
    finally:
        srv.stop()

for n in (sys.argv[1:] or ["control", "index", "checkpoint", "predicted"]):
    case(n)
