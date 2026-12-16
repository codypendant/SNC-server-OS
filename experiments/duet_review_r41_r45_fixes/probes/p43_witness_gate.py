"""p43: does the witness's member-only gate for Paxos acceptor verbs hold
against whitespace variants? Duet, PR #332 head f84f588b.
Run: cd tests && OPENSSL35=... python3 -I ../../probes/p43_witness_gate.py BUILD (path args)."""
import os, sys, tempfile
sys.argv = [sys.argv[0], sys.argv[1]]
sys.path.insert(0, os.environ["SNC_TESTS"])
import test_port_auth as pa  # noqa
lx = pa.lx

work = tempfile.mkdtemp(prefix="p43-")
pr = lx.Procs(work)
ca = pa.CA(work)
try:
    (w,) = lx.free_ports(1)
    pa.witnesses(pr, work, ca, ["w1"], [w])
    op = ca.issue("operator", "op")
    member = f"{ca.dir}/w1"
    print("before   READ placement (member):", pa.tls_ask(w, "READ placement", member))
    cases = [
        ("control: 'COMMIT placement 7 forged-a'", "COMMIT placement 7 forged-a"),
        ("tab:     'COMMIT\\tplacement 8 forged-b'", "COMMIT\tplacement 8 forged-b"),
        ("space:   ' COMMIT placement 9 forged-c'", " COMMIT placement 9 forged-c"),
        ("tab:     'PREPARE\\tplacement 1 99 0 -'", "PREPARE\tplacement 1 99 0 -"),
        ("space:   ' ACCEPT placement 1 99 1 x'", " ACCEPT placement 1 99 1 x"),
        ("CR/tab:  '\\t\\tCOMMIT placement 10 forged-d'", "\t\tCOMMIT placement 10 forged-d"),
    ]
    for what, line in cases:
        before = open(f"{work}/w1.state", "rb").read()
        r = pa.tls_ask(w, line, op)
        after = open(f"{work}/w1.state", "rb").read()
        print(f"operator {what}: reply={r!r} state_changed={before != after}")
    print("after    READ placement (member):", pa.tls_ask(w, "READ placement", member))
    print("member control 'COMMIT\\tplacement 11 by-member':", pa.tls_ask(w, "COMMIT\tplacement 11 by-member", member),
          "then READ:", pa.tls_ask(w, "READ placement", member))
finally:
    pr.stop()
# positive control appended: a member's tab-variant COMMIT is still served
