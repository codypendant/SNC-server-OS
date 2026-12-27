#!/usr/bin/env python3
"""Duet probes for #706: (a) sequenced DELETE naming a session never opened; (b) sequenced deposit naming a
non-session object (the account) as its session; (c) seq 0; (d) a session opened, then the same request resent
under a second session (client rule only, expected to run twice)."""
import os, struct, sys, time
sys.argv = [sys.argv[0], "step", "0", "1", "replayed"]
import types
src = open("/home/user/w490/experiments/afr_session_expiry/session_open.py").read().split("\ndef main():")[0]
so = types.ModuleType("so"); so.__file__ = "/home/user/w490/experiments/afr_session_expiry/session_open.py"
exec(compile(src, so.__file__, "exec"), so.__dict__)
lib = so.lib
d = lib.work_dir("duet706"); lp, port, adm = lib.free_ports(3); la, auth = lib.authority(d, lp)
srv = lib.server(d, "n", port, adm, ["--leases", f"127.0.0.1:{lp}", "--lease-authority", auth, "--checkpoint-s", "1"])
try:
    ports = [port]
    oid = so.create(ports); oid2 = so.create(ports)
    sids = so.open_sessions(ports)
    bogus = b"\x01" * 16
    r = lib.call(port, lib.frame(lib.DELETE, 0, struct.pack("<16sQ", bogus, 1), target=oid2, flags=lib.SEQ))
    print("(a) sequenced DELETE, session never opened: status", r["status"], "| account still there:",
          lib.call(port, lib.frame(lib.EXEC, lib.GET_BALANCE, target=oid2))["status"] == 0)
    b0 = so.balance(ports, oid)
    r = lib.call(port, so.deposit_frame(oid, 1, 100, oid))
    print("(b) account ID used as session: status", r["status"], "balance moved", so.balance(ports, oid) - b0)
    r = lib.call(port, so.deposit_frame(sids[0], 0, 100, oid))
    print("(c) seq 0: status", r["status"], "balance moved", so.balance(ports, oid) - b0)
    s1 = so.seq_deposit(ports, 0, sids, oid, 1, 100)
    s2 = so.open_sessions(ports)
    t = so.seq_deposit(ports, 0, s2, oid, 1, 100)
    print("(d) same deposit under a second session:", s1, t, "balance moved", so.balance(ports, oid) - b0)
    r = lib.call(port, lib.frame(7, 0, struct.pack("<16sQ", b"\x02"*16, 9) + b"junk", flags=lib.SEQ))
    print("(e) OPEN with a sequenced prefix and a payload: status", r["status"], "id", r["id"].hex() if r["status"] == 0 else "")
finally:
    srv.stop()
