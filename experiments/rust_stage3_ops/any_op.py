#!/usr/bin/env python3
"""Can a client reach a check that ends the C++ process (docs/RUST_STAGE3_RESULT.md, S3-7)? It sends every operation
code from 0 to 1100 and some large ones, with fitting, short, long and random arguments, as EXEC, CREATE and DELETE,
plain and with a number of a session, to one account after another. Then 60,000 random transfers, deposits and follow-up codes among
four accounts on two shards, 1,000 at a time, so that outboxes fill. The server must answer each and live.
Prints a digest of the first part's answers (status and code of each): the same for both engines.

Usage: any_op.py BUILD_DIR [SEED]"""
import collections
import hashlib
import os
import random
import shutil
import struct
import sys
import tempfile

seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
sys.argv = sys.argv[:2]
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests"))
import test_fail_closed as fc  # noqa: E402
import test_retry_refund as rr  # noqa: E402
import witness_state  # noqa: E402

rnd = random.Random(seed)
work = tempfile.mkdtemp(prefix="snc-any-op-")
auth = witness_state.Authority(fc.BUILD, work)
n = rr.start(work + "/d", auth, 2)
c = rr.Client(n.base)
ids = [c.create(1000) for _ in range(6)]
sid = c.ask(rr.OPEN)[3]
seen, digest, asked = collections.Counter(), hashlib.sha256(), 0
for op in [*range(1101), 1 << 16, (1 << 31) - 1, (1 << 32) - 1]:
    bodies = [b"", bytes(1), rnd.randbytes(9), rnd.randbytes(16), rnd.randbytes(24), bytes(80), rnd.randbytes(300)]
    bodies += [struct.pack("<Qq", 1, 5), struct.pack("<QB7x", 1, 0), struct.pack("<qQ16s", 1, 1, ids[1])]
    for kind in (rr.EXEC, rr.CREATE, rr.DELETE) if op in range(990, 1030) or op < 300 else (rr.EXEC,):
        for body in bodies:
            for numbered in (False, True):
                asked += 1
                target = bytes(16) if kind == rr.CREATE else ids[asked % 6]
                sent = sid + struct.pack("<Q", asked) + body if numbered else body
                r = c.ask(kind, op, target, sent, rr.SEQUENCED if numbered else 0)
                seen[r[0]] += 1
                digest.update(struct.pack("<HH", r[0], r[1]))
                if kind == rr.DELETE and r[0] == 0:
                    ids[asked % 6] = c.create(1000)
print(f"{asked} requests, answers by status {dict(sorted(seen.items()))}, digest {digest.hexdigest()[:16]}")
cs = [rr.Client(n.base + s) for s in (0, 1)]
ids = [k.create(10**9) for k in cs for _ in range(2)]  # two on each shard
late = collections.Counter()
for _ in range(30):
    for k in cs:
        for _ in range(1000):
            a, b = rnd.sample(ids, 2)
            op = rnd.choice([1008] * 8 + [1003, 1009, 1010, 1011, 1012, 1013])
            args = struct.pack("<16sqQ", b, rnd.choice([1, 5, 10**10]), 1) if op == 1008 else struct.pack("<Qq", 1, 5)
            k.send(rr.EXEC, op, a, args)
    for k in cs:
        for _ in range(1000):
            r = k.recv()
            late[r[:2]] += 1
assert n.p.poll() is None and late[(6, 4)] > 0, late  # a full outbox
print(f"60000 requests in batches of 2000, answers by status and code {dict(sorted(late.items()))}, server alive")
rr.kill(n)
auth.stop()
shutil.rmtree(work)
