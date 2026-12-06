#!/usr/bin/env python3
"""bench/outbox_reconcile.py on a made-up run: queued credits reconcile; a lost and a duplicated credit that cancel in
the total are both found; a created account missing from the table is found. Run from the repository root."""
import json
import os
import struct
import subprocess
import sys
import tempfile


def acct(i):
    return f"{1:016x}{i + 1:016x}"


def key(i):
    return struct.pack("<QQ", 1, i + 1).hex()


def run(d, bal, pend):
    open(f"{d}/bal", "w").write("".join(f"{key(i)} {b}\n" for i, b in bal.items()))
    open(f"{d}/pend", "w").write("".join(f"{key(i)} {b}\n" for i, b in pend.items()))
    p = subprocess.run([sys.executable, "bench/outbox_reconcile.py", f"{d}/acks", f"{d}/bal", f"{d}/pend", "100"],
                       capture_output=True, text=True)
    return p.returncode, json.loads(p.stdout)


def main():
    d = tempfile.mkdtemp(prefix="snc-reconcile-")
    open(f"{d}/acks", "w").write(
        "".join(f"c {acct(i)} {'0' * 32} 0 1\n" for i in range(5))
        + f"a {acct(0)} {acct(1)} 5 6\na {acct(0)} {acct(2)} 7 8\na {acct(3)} {acct(1)} 9 10\no {acct(1)} {1:032x} 1 2\n")
    good = True
    rc, r = run(d, {0: 98, 1: 101, 2: 100, 3: 99, 4: 100}, {1: 1, 2: 1})
    good &= rc == 0 and r["short"] == r["over"] == 0 and r["pending_sum"] == 2
    print("ok  " if good else "FAIL", "credits still queued in the outbox reconcile", r)
    rc, r = run(d, {0: 98, 1: 103, 2: 100, 3: 99, 4: 100}, {2: 0})
    ok = rc == 1 and r["short"] == 1 and r["over"] == 1 and r["short_units"] == r["over_units"] == 1 \
        and r["balance_sum"] + r["pending_sum"] == 500
    print("ok  " if ok else "FAIL", "a lost and a duplicated credit that cancel in the total are both found", r)
    good &= ok
    rc, r = run(d, {0: 98, 1: 101, 2: 100, 3: 99}, {1: 1, 2: 1})
    ok = rc == 1 and r["missing_created"] == 1 and r["short"] == r["short_units"] == r["over"] == 0
    print("ok  " if ok else "FAIL", "a created account missing from the table is found", r)
    good &= ok
    for f in os.listdir(d):
        os.remove(f"{d}/{f}")
    os.rmdir(d)
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
