#!/usr/bin/env python3
"""Duet probe for PR 834 (rule C, second part) and S2-7.
Usage: ooo_tear.py BIG_FLUSH WORK NAME=READER...   (a READER reads directories on stdin; big_flush read / read_log)
Part 1: out-of-order tears of the last (never acknowledged) flush: its opening and closing blocks on disk, middle
blocks zero or stale. Healthy: every engine should start and keep all earlier flushes.
Part 2: an acknowledged flush P whose closing frame or padding is damaged, then a later flush Q of 1 or 2 blocks.
"""
import collections, os, random, shutil, struct, subprocess, sys

BLOCK, FRAME = 4096, 72
big, work = sys.argv[1], sys.argv[2]
readers = dict(a.split("=", 1) for a in sys.argv[3:])
WAL = "wal/s000/0000000000000001.wal"


def frames(b):
    out = []
    for at in range(BLOCK, len(b) - FRAME, 8):
        if struct.unpack_from("<I", b, at + 4)[0] == FRAME and struct.unpack_from("<H", b, at + 16)[0] == 6 \
                and struct.unpack_from("<I", b, at + 52)[0] == 16:
            out.append((at, struct.unpack_from("<Q", b, at + 8)[0], struct.unpack_from("<Q", b, at + 56)[0]))
    return out


def base(name, counts):
    d = f"{work}/base_{name}"
    if not os.path.exists(d):
        subprocess.run([big, "write", d, *map(str, counts)], check=True, capture_output=True)
    with open(f"{d}/{WAL}", "rb") as f:
        return d, f.read()


def run(d, image):
    img = f"{work}/img"
    if os.path.exists(img):
        shutil.rmtree(img)
    shutil.copytree(d, img)
    with open(f"{img}/{WAL}", "r+b") as f:
        f.write(image)
    return {n: subprocess.run(r.split(), input=img + "\n", capture_output=True, text=True).stdout.strip() or "refused (no output)"
            for n, r in readers.items()}


def verdict(said, need):
    s = said.split()
    if s[0] != "ok":
        return "refused"
    return "start" if int(s[1]) >= need else f"start-LOST(last {s[1]} < {need})"


table = collections.defaultdict(collections.Counter)
examples = {}


def record(kind, said, need):
    v = {n: verdict(x, need) for n, x in said.items()}
    oks = {x.split()[1:3][0] + " " + x.split()[2] + " " + x.split()[3] for x in said.values() if x.startswith("ok")}
    same = "same" if len(oks) <= 1 else "DIFFER"
    key = tuple(sorted(v.items())) + (("records", same),)
    table[kind][key] += 1
    examples.setdefault((kind, key), said)


rng = random.Random(834)
# ---- Part 1
for where, pre in (("second in segment", [20]), ("first in segment", [])):
    for n in (25, 40, 120, 20000):
        d, whole = base(f"{len(pre)}_{n}", pre + [n])
        fr = frames(whole)
        (o, _, _), (c, _, _) = fr[-2], fr[-1]
        need = sum(pre)
        b0, b1 = o // BLOCK, (c + FRAME - 1) // BLOCK
        mids = list(range(b0 + 1, b1))
        nb = b1 - b0 + 1
        label = f"{where}, {nb}-block flush"
        singles = mids if len(mids) <= 60 else sorted(rng.sample(mids, 58) + [b0 + 512, b0 + 513])
        cases = []
        for m in singles:
            cases.append(("hole of 1 middle block, zeros", [m], "zero"))
            cases.append(("hole of 1 middle block, stale random bytes", [m], "random"))
            if pre:
                cases.append(("hole of 1 middle block, stale copy of an older block", [m], "older"))
        if mids:
            cases.append(("all middle blocks zero", mids, "zero"))
            for _ in range(min(30, len(mids))):
                i = rng.randrange(len(mids)); j = rng.randrange(i, len(mids))
                cases.append(("random run of middle blocks zero", mids[i:j + 1], "zero"))
            for _ in range(min(30, len(mids))):
                cases.append(("random middle blocks zero (scattered)", [m for m in mids if rng.random() < 0.5] or mids[:1], "zero"))
            cases.append(("misdirected: copy of the flush's own opening block in a middle block", mids[len(mids) // 2:len(mids) // 2 + 1], "own"))
        for k in range(1, 8):
            cases.append(("opening block's sectors k..7 missing, closing block there", [(b0, k)], "sectors"))
        for kind, blocks, how in cases:
            image = bytearray(whole)
            for blk in blocks:
                if how == "sectors":
                    blk, k = blk
                    image[blk * BLOCK + k * 512:(blk + 1) * BLOCK] = bytes(BLOCK - k * 512)
                    continue
                fill = {"zero": bytes(BLOCK), "random": rng.randbytes(BLOCK),
                        "older": whole[BLOCK:2 * BLOCK], "own": whole[b0 * BLOCK:(b0 + 1) * BLOCK]}[how]
                image[blk * BLOCK:(blk + 1) * BLOCK] = fill
            record(f"P1 {label}: {kind}", run(d, image), need)

# ---- Part 2: acknowledged P damaged at its end, later flush Q
for qn, qlabel in ((5, "1-block Q"), (20, "2-block Q"), (40, "3-block Q")):
    d, whole = base(f"ack_{qn}", [30, 20, qn])
    fr = frames(whole)
    pc = fr[3][0]  # closing frame of P (flush 2)
    need = 50
    pend = (pc + FRAME + BLOCK - 1) // BLOCK * BLOCK
    for bit in range(0, FRAME * 8, 7):
        image = bytearray(whole); image[pc + bit // 8] ^= 1 << (bit % 8)
        record(f"P2 {qlabel}: one bit of P's closing frame flipped", run(d, image), need)
    for at in range(pc + FRAME, pend, 97):
        image = bytearray(whole); image[at] = 0x5a
        record(f"P2 {qlabel}: one byte of P's padding not zero", run(d, image), need)
    image = bytearray(whole); image[pc - 40] ^= 1
    record(f"P2 {qlabel}: control, P's last record damaged", run(d, image), need)

for kind in sorted(table):
    print(kind)
    for key, n in table[kind].items():
        print(f"   {n:4}  " + "  ".join(f"{a}={b}" for a, b in key))
print("\nexamples of non-uniform rows:")
for (kind, key), said in examples.items():
    if any(v != "start" for a, v in key if a != "records") or ("records", "DIFFER") in key:
        print(kind, said)
