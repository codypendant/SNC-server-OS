#!/usr/bin/env python3
"""Duet 834 probe: tears of a REAL C++ server flush (> 2 MiB) read by C++ (big_flush read), the Rust reader at the PR
head (rust_head = rdr834_main.rs) and Duet's Python rule C (rulec_check.py). The chosen flush F is made the flush in
flight: everything behind its closing block, and every later segment, is removed first.
Usage: p2_head_sweep.py LIVE_DIR SEGMENT_NAME F_FIRST RULEC_DIR"""
import collections, glob, os, random, shutil, struct, subprocess, sys, tempfile

SRC, SEG, FFIRST, RULEC = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
sys.path.insert(0, RULEC)
import rulec_check as rc  # noqa: E402

BLOCK, SEC, W = 4096, 512, 2 << 20
R = {"cxx": "/tmp/duet834/bin/big_flush read", "head": "/tmp/duet834/bin/rust_head"}
work = tempfile.mkdtemp(dir="/tmp/duet834/work", prefix="p2h-")
d = f"{work}/d"
shutil.copytree(SRC, d)
segs = sorted(glob.glob(f"{d}/wal/s000/*.wal"))
wal = f"{d}/wal/s000/{SEG}"
for s in segs:
    if s > wal:
        os.remove(s)
buf = bytearray(open(wal, "rb").read())
fr = rc.frames(bytes(buf))
F = [f for f in fr if f[1] == FFIRST]
assert len(F) == 2, F
START, CLOSE = F[0][0], F[1][0]
END = -(-(CLOSE + 72) // BLOCK) * BLOCK
LAST = F[0][2]
buf[END:] = bytes(len(buf) - END)
prev = [f for f in fr if f[2] == FFIRST - 1]
PREV = prev[0][0]  # opening frame of the acknowledged flush P
PCLOSE = prev[1][0]
ACKED = FFIRST - 1
print(f"F: LSN {FFIRST}..{LAST}, bytes {START}..{END} ({(END - START) / 2**20:.2f} MiB); P opens at {PREV}, closes at {PCLOSE}")
whole = bytes(buf)
rng = random.Random(834)


def cases():
    yield "H whole", [], None
    yield "H none of F", [(START, END)], None
    for at in range(START + SEC, END, 32 * SEC):
        yield "H cut at a sector", [(at, END)], None
    for _ in range(60):
        at = START + rng.randrange((END - START) // SEC) * SEC
        yield "H one sector missing", [(at, at + SEC)], None
    for b in range(START, END, 8 * BLOCK):
        yield "H one block missing", [(b, b + BLOCK)], None
    for _ in range(60):
        keep = rng.random()
        yield "H random sectors", [(a, a + SEC) for a in range(START, END, SEC) if rng.random() > keep], None
    units = [(a, min(a + W, END)) for a in range(START, END, W)]
    for _ in range(60):
        z = []
        for a, b in units:
            r = rng.random()
            if r < 0.33:
                z.append((a, b))
            elif r < 0.66:
                z.append((a + rng.randrange((b - a) // SEC) * SEC, b))
        yield "H 2 MiB units none/prefix/all", z, None
    for _ in range(30):
        at = PREV + rng.randrange((START - PREV) // SEC) * SEC
        z = [(at, at + SEC)] + [(a, b) for a, b in units if rng.random() < 0.5]
        yield "D acked flush damaged + tear", z, None
    for _ in range(30):
        at = PREV + rng.randrange((START - PREV) // SEC) * SEC
        yield "D acked damaged, F frames gone", [(at, at + SEC), (START, START + BLOCK), (END - BLOCK, END)], None
    pblk = PCLOSE // BLOCK * BLOCK
    yield "L(a) P closing block + F frames gone, F records intact", [(pblk, pblk + BLOCK), (START, START + BLOCK), (END - BLOCK, END)], None
    for at in [END, END + 7, END + 4095, END + 65536, len(whole) - 1]:
        yield "D(b) one byte behind F's closing block, F whole", [], at
        mid = START + rng.randrange((END - START) // SEC) * SEC
        yield "D(b) one byte behind F's closing block, F torn", [(mid, mid + SEC)], at


def reuse_images():
    """(c) a segment used before: an older log's bytes behind F; F torn and whole."""
    for torn in (False, True):
        img = bytearray(whole)
        img[END:END + 3 * BLOCK] = whole[PREV:PREV + 3 * BLOCK]
        if torn:
            mid = START + (END - START) // 2 // BLOCK * BLOCK
            img[mid:mid + BLOCK] = bytes(BLOCK)
        yield f"D(c) old log bytes behind F, F torn {torn}", img


def read(img):
    open(wal, "wb").write(img)
    out = {}
    for n, c in R.items():
        o = subprocess.run(c.split(), input=d + "\n", capture_output=True, text=True).stdout.strip()
        out[n] = o
    global count
    count += 1
    if count % 8 == 1:
        v = rc.verdicts(f"{d}/wal/s000", only={"C"})["C"]
        out["pyC"] = "ok %d" % v[1] if v[0] == "ok" else "refused " + v[1]
    return out


count = 0
tab = collections.defaultdict(collections.Counter)
diff = collections.Counter()
bad = []


def judge(kind, out):
    for n, o in out.items():
        w = o.split()[0] if o else "error"
        if w == "ok":
            last = int(o.split()[1])
            w = "ok-full" if last >= ACKED else "ok-SHORT"
        tab[kind][n, w] += 1
        if kind.startswith("H") and w != "ok-full":
            bad.append((kind, n, o[:160]))
        if kind.startswith("D") and n == "head" and w != "refused":
            bad.append((kind, n, o[:160]))
    c, h = out["cxx"].split(), out["head"].split()
    if c[0] == "ok" and h[0] == "ok":
        diff["same records/hash"] += c[1:4] == h[1:4]
        diff["different records/hash"] += c[1:4] != h[1:4]
        diff["same torn count"] += c[4] == h[4]
        diff["open group delivered"] += "open=true" in out["head"]
    if "pyC" in out and out["pyC"].split()[0] != out["head"].split()[0]:
        diff["head vs pyC verdict differ"] += 1
        bad.append((kind, "head-vs-pyC", out["head"][:100] + " | " + out["pyC"][:100]))


for kind, zs, byte in cases():
    img = bytearray(whole)
    for a, b in zs:
        img[a:b] = bytes(b - a)
    if byte is not None:
        img[byte] = 0x5A
    judge(kind, read(img))
for kind, img in reuse_images():
    judge(kind, read(img))
for k, c in tab.items():
    print(f"{k:58}", "  ".join(f"{n}:{w} {v}" for (n, w), v in sorted(c.items())))
print("compare:", dict(diff))
print("unexpected:", len(bad))
for b in bad[:20]:
    print("  ", b)
shutil.rmtree(work)
