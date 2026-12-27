#!/usr/bin/env python3
"""One sequence of acceptor requests (edge ballots and versions) to a lone C++ and a lone Rust witness;
replies and final state files compared. Usage: ballot_probe.py CXX RUST WORKDIR"""
import os, socket, subprocess, sys, time
cxx, rs, work = sys.argv[1:4]
os.makedirs(work, exist_ok=True)
M = "18446744073709551615"
SEQ = [
 "PREPARE m 1 5 0 -", "PREPARE m 1 5 0 -",            # duplicate ballot: NACK
 "PREPARE m 1 4 0 -",                                   # older ballot
 "ACCEPT m 1 5 1 v5",                                   # accept at promised
 "ACCEPT m 1 5 1 v5b",                                  # same ballot, other value
 "ACCEPT m 1 4 1 old",                                  # old ballot
 "PREPARE m 1 6 0 -", "ACCEPT m 1 5 1 late5",           # proposer at 5 after promise 6
 f"PREPARE m 1 {M} 0 -",                                # highest ballot
 f"ACCEPT m 1 {M} 1 top", f"PREPARE m 1 {M} 0 -",        # nobody can promise above it
 "ACCEPT m 1 99 1 lower",
 "PREPARE m 1 18446744073709551616 0 -",                # over u64
 "PREPARE m 1 -1 0 -", "ACCEPT m 1 -1 1 neg", "PREPARE m 1 +7 0 -",
 "PREPARE m 1 7abc 0 -", "ACCEPT m 1 0 1 zero", "PREPARE m 1 0 0 -",
 "COMMIT m 1 top", "READ m", "PREPARE m 2 3 1 top", "ACCEPT m 2 3 2 two", "COMMIT m 2 two",
 f"PREPARE n {M} 1 18446744073709551614 x", f"ACCEPT n {M} 1 {M} y", f"COMMIT n {M} z", "READ n",
 f"PREPARE n {M} 2 18446744073709551614 x", "PREPARE n 1 1 0 -",
 "PREPARE p 0 1 0 -", "ACCEPT p 0 1 0 -", "PLACEMENT CAS -1 x", "PLACEMENT CAS 5abc x",
 "PLACEMENT CAS 0 x", "PLACEMENT INIT", "PLACEMENT INIT   ", "PLACEMENT GET", "PLACEMENT BOGUS",
 "PLACEMENT INIT a", "PLACEMENT INIT b", "PLACEMENT INIT a", "PLACEMENT CAS 1 b", "PLACEMENT CAS 1 c",
 "PLACEMENT SYNC", "PLACEMENT SYNC MOVE", "PLACEMENT GET",
 "DEBUG SKIP-COMMIT", "DEBUG NEXT-BALLOT", "DEBUG SET-COUNTER -1", "DEBUG PROPOSE ha/0 x", "DEBUG PROPOSE debug/a",
 "DEBUG FAIL-PERSIST nope", "DEBUG CLOCK-OFFSET-MS +5", "HEALTH", "", "   ", "NOPE x",
 "PREPARE", "ACCEPT m", "COMMIT m", "COMMIT m x", "PREPARE m 3 9 2", "READ",
]

def free_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p
def ask(port, line):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=5) as s:
            s.sendall(line.encode() + b"\n"); data = b""
            while not data.endswith(b"\n"):
                d = s.recv(65536)
                if not d: break
                data += d
            return data.rstrip(b"\n").decode(errors="replace")
    except OSError as e:
        return f"<{e.__class__.__name__}>"
def run(binary, tag, debug):
    path = os.path.join(work, f"s.{tag}.{debug}")
    if os.path.exists(path): os.unlink(path)
    port = free_port()
    p = subprocess.Popen([binary, "--port", str(port), "--state", path, "--new-state", "1", "--debug", debug],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    while ask(port, "READ up").startswith("<"): time.sleep(0.02)
    out = []
    for l in SEQ:
        r = ask(port, l)
        if l.startswith("DEBUG NEXT-BALLOT") and r.startswith("BALLOT"): r = "BALLOT <n>"
        if " ballots=" in r: r = r.split(" ballots=")[0] + " ballots=<..>"
        out.append(r)
    p.kill(); p.wait()
    return out, open(path, "rb").read()
diffs = 0
for debug in ("1", "0"):
    c, cf = run(cxx, "c", debug); r, rf = run(rs, "r", debug)
    for l, a, b in zip(SEQ, c, r):
        flag = "SAME" if a == b else "DIFF"; diffs += a != b
        print(f"{flag} debug={debug} {l!r}\n   C++ : {a}\n   Rust: {b}")
    print("FILES", "SAME" if cf == rf else "DIFF", f"debug={debug}")
    if cf != rf: print(cf.decode(errors='replace')); print(rf.decode(errors='replace'))
print(f"{2*len(SEQ)} requests, {diffs} replies differ")
