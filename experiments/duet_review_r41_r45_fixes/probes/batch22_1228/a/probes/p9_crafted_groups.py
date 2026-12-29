#!/usr/bin/env python3
"""Duet 834 probe p9: crafted logs with atomic groups, read by the Rust reader at the PR head (rust_head) and by C++
(xengine read). Base directory from `xengine write`; its stream-0 segments are replaced by crafted ones.
Usage: p9_crafted_groups.py XENGINE"""
import glob, os, shutil, struct, subprocess, sys, tempfile

XE = sys.argv[1]
os.environ.setdefault("DUET_CRC_LIB", "/tmp/duet834/bin/libcrc32c.so")
sys.path.insert(0, "/tmp/duet834/rev/experiments/duet_review_r41_r45_fixes/probes/batch20_1228")
import rulec_check as rc  # noqa: E402

BLOCK, FRAME = 4096, 72
work = tempfile.mkdtemp(prefix="p9-", dir="/tmp/duet834/work")
d = f"{work}/d"
subprocess.run([XE, "write", d], check=True, capture_output=True)
sdir = f"{d}/wal/s000"
segs = sorted(glob.glob(f"{sdir}/*.wal"))
head0 = bytearray(open(segs[0], "rb").read()[:BLOCK])
for s in segs:
    os.remove(s)


def header(first, nonce):
    h = bytearray(head0)
    struct.pack_into("<QQ", h, 16, nonce, first)
    struct.pack_into("<I", h, 12, 0)
    struct.pack_into("<I", h, 12, rc.crc(bytes(h[:48])))
    return h


def record(lsn, gn, pl=b"\x01" * 40):
    total = (56 + len(pl) + 7) & ~7
    r = bytearray(total)
    struct.pack_into("<IQHHI", r, 4, total, lsn, 2, 1 if gn else 0, 7)
    struct.pack_into("<QQ", r, 24, 1, lsn)  # id
    struct.pack_into("<QHHI", r, 40, lsn, 1, 0, len(pl))
    r[56:56 + len(pl)] = pl
    struct.pack_into("<I", r, 0, rc.crc(bytes(r[4:])))
    return bytes(r)


def frame(first, last, nonce):
    f = bytearray(FRAME)
    struct.pack_into("<I", f, 4, FRAME)
    struct.pack_into("<Q", f, 8, first)
    f[16] = 6
    f[52] = 16
    struct.pack_into("<QQ", f, 56, last, nonce)
    struct.pack_into("<I", f, 0, rc.crc(bytes(f[4:])))
    return bytes(f)


def segment(first, nonce, flushes, size=1 << 20, opened_only=()):
    """flushes: list of lists of (lsn, gn). opened_only: indexes of flushes cut after their records (no closing frame)."""
    b = bytearray(header(first, nonce))
    for i, f in enumerate(flushes):
        fr = frame(f[0][0], f[-1][0], nonce)
        b += fr
        for lsn, gn in f:
            b += record(lsn, gn)
        if i not in opened_only:
            b += fr
        b += bytes(-len(b) % BLOCK)
    b += bytes(size - len(b))
    return b


def put(first, data):
    open(f"{sdir}/{first:016x}.wal", "wb").write(data)


def read():
    h = subprocess.run(["/tmp/duet834/bin/rust_head"], input=d + "\n", capture_output=True, text=True).stdout.strip()
    x = subprocess.run([XE, "read", d], capture_output=True, text=True)
    if x.returncode:
        xs = "refused " + x.stderr.strip()[-90:]
    else:
        recs = [l.split()[1] for l in x.stdout.splitlines() if l.startswith("rec ")]
        end = [l for l in x.stdout.splitlines() if l.startswith("end ")][0]
        xs = f"ok lsns={','.join(recs)} {end}"
    return h, xs


def lsns_rust():
    return None


def clear():
    for s in glob.glob(f"{sdir}/*.wal"):
        os.remove(s)


N1, N2 = 0x1111, 0x2222
cases = []
# G1: a group over two segments: 4,5 open at the end of segment 1, its last record 6 begins segment 2.
clear(); put(1, segment(1, N1, [[(1, 0), (2, 0), (3, 0)], [(4, 1), (5, 1)]])); put(6, segment(6, N2, [[(6, 0), (7, 0)]]))
cases.append(("G1 group 4-6 over two segments (writer never makes it)", "4,5 dropped; 6 is the group's last", read()))
# G1b: the same, but segment 1's group is cut (its last record lost) and segment 2 begins with a new record: a restart.
clear(); put(1, segment(1, N1, [[(1, 0), (2, 0), (3, 0)], [(4, 1), (5, 1)]], opened_only=(1,))); put(6, segment(6, N2, [[(6, 0)]]))
cases.append(("G1b group cut at a torn end, restart segment", "1-3 and 6; hole 5", read()))
# G3: a whole group, then garbage in the rest of its block (a torn later flush whose frame is damaged)
clear(); b = bytearray(segment(1, N1, [[(1, 0), (2, 1), (3, 0)]])); end = len(b.rstrip(b"\0")); b[end + 8:end + 40] = b"\x77" * 32; put(1, b)
cases.append(("G3 whole group, garbage after its flush in the same block", "accept 1-3", read()))
# G4: a group cut (record 3 missing) inside a torn flush whose closing frame survives, garbage inside the hole
clear(); b = bytearray(segment(1, N1, [[(1, 0)], [(2, 1), (3, 1), (4, 0), (5, 0)]]))
at = BLOCK * 2 + FRAME + len(record(2, 1))
b[at:at + len(record(3, 1))] = b"\x55" * len(record(3, 1)); put(1, b)
cases.append(("G4 group 2-4 cut by damage inside a torn flush, closing frame kept", "accept 1; hole 4", read()))
# G5: the same, and a byte behind the closing frame's block
b2 = bytearray(b); last = len(b2.rstrip(b"\0")); b2[-(-last // BLOCK) * BLOCK + 100] = 1; put(1, b2)
cases.append(("G5 G4 plus a byte behind the closing block", "refuse (rule C)", read()))
# G6: a group spanning two flushes (writer never makes it), both whole
clear(); put(1, segment(1, N1, [[(1, 0), (2, 1)], [(3, 1), (4, 0)]]))
cases.append(("G6 group 2-4 over two whole flushes", "as one group", read()))
# G7: a group spanning two flushes, the second flush torn before 4: frame of flush 1 closes at 2
clear(); b = bytearray(segment(1, N1, [[(1, 0), (2, 1)], [(3, 1), (4, 0), (5, 0)]])); at = BLOCK * 2 + FRAME + len(record(3, 1)); b[at:at + 64] = bytes(64); put(1, b)
cases.append(("G7 group over two flushes, second torn", "accept 1; hole 3 (physical end)", read()))
# G8: as G7 but the hole is in the first flush's tail: group record 2 is the last of flush 1 and lost
clear(); put(1, segment(1, N1, [[(1, 0), (2, 0), (3, 1)], [(4, 1), (5, 0)]]))
b = bytearray(open(f"{sdir}/{1:016x}.wal", "rb").read()); at = BLOCK + FRAME + 2 * len(record(1, 0)); b[at:at + 8] = bytes(8); put(1, b)
cases.append(("G8 record 3 (group open) damaged in the acknowledged flush, next flush whole", "refuse (rule C/D02-1)", read()))

# G9-G11 (new head's second part of rule C): the acknowledged flush P's closing frame damaged, then a later flush T of
# one block (G9), of two blocks (G10), and one block whose opening frame is damaged too (G11, two faults).
for name, recs, hit_open in [("G9 one-block T", [(4, 0), (5, 0)], False), ("G10 two-block T", [(4, 0)] + [(i, 0) for i in range(5, 60)], False),
                             ("G11 one-block T, its opening frame damaged too", [(4, 0), (5, 0)], True)]:
    clear(); b = bytearray(segment(1, N1, [[(1, 0), (2, 0), (3, 0)], recs]))
    pclose = BLOCK + FRAME + 3 * len(record(1, 0)); b[pclose + 3] ^= 1
    if hit_open: b[2 * BLOCK + 9] ^= 1
    put(1, b)
    cases.append((name + ": P's closing frame damaged", "refuse (T acknowledged)" if not hit_open else "stated limit (two faults)", read()))
for name, want, (h, x) in cases:
    print(f"{name}\n   want: {want}\n   rust: {h}\n   C++ : {x}")
shutil.rmtree(work)
