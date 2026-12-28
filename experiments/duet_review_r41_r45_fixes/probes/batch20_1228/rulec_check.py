#!/usr/bin/env python3
"""Duet probe: rule C (PR 827 rev 3, section 2) as a checker over WAL files, beside today's 2 MiB check, check K and
D02-1. Frame/record layout from docs/formats/WAL.md; frame matcher as Duet's p1_live_flush.py `frames()`; walk as
rust/src/wal.rs `scan` at dda90e9b.

Library use: verdicts(path_to_stream_dir) -> {"today": ..., "none": ..., "K": ..., "C": ...}
Each value is ("ok", last_lsn) or ("refused", reason).
CLI: rulec_check.py DIR...  (DIR is a data dir; stream 0)  prints one line per dir.
"""
import ctypes, glob, os, struct, sys

_lib = ctypes.CDLL(os.environ.get("DUET_CRC_LIB", "/tmp/duet827c/bin/libcrc32c.so"))
_lib.crc32c.restype = ctypes.c_uint32
_lib.crc32c.argtypes = [ctypes.c_char_p, ctypes.c_size_t]

BLOCK, FRAME, RH, MAX_PAYLOAD, MAX_FLUSH = 4096, 72, 56, 1 << 20, 2 << 20


def crc(b):
    return _lib.crc32c(bytes(b), len(b))


def u16(b, o): return struct.unpack_from("<H", b, o)[0]
def u32(b, o): return struct.unpack_from("<I", b, o)[0]
def u64(b, o): return struct.unpack_from("<Q", b, o)[0]


def rsize(pl): return (RH + pl + 7) & ~7


def whole(buf, at):
    if at + RH > len(buf): return None
    total, pl = u32(buf, at + 4), u32(buf, at + 52)
    if at + total > len(buf) or pl > MAX_PAYLOAD or rsize(pl) != total: return None
    return total if crc(buf[at + 4:at + total]) == u32(buf, at) else None


def decode(buf, at):
    t = whole(buf, at)
    if t is None or u16(buf, at + 16) not in (1, 2, 3) or u16(buf, at + 18) != 0: return None
    return u64(buf, at + 8), t


def frame(buf, at):
    if at + FRAME > len(buf): return None
    if u32(buf, at + 4) != FRAME or u16(buf, at + 16) != 6 or u32(buf, at + 52) != 16: return None
    if crc(buf[at + 4:at + FRAME]) != u32(buf, at): return None
    return u64(buf, at + 8), u64(buf, at + 56), u64(buf, at + 64)  # first, last, nonce


def frames(buf, start=BLOCK):
    """All valid frames at 8-aligned offsets >= start: (at, first, last, nonce). Fast: look for the length 72."""
    pat = struct.pack("<I", FRAME)
    out, i = [], buf.find(pat, start + 4)
    while i >= 0:
        at = i - 4
        if at >= start and at % 8 == 0:
            f = frame(buf, at)
            if f: out.append((at, *f))
        i = buf.find(pat, i + 1)
    return out


def walk(buf, expected):
    off = BLOCK
    while True:
        d = decode(buf, off) if off < len(buf) else None
        if d and d[0] == expected:
            expected += 1; off += d[1]; continue
        if off < len(buf) and frame(buf, off):
            off += FRAME; continue
        be = (off // BLOCK + 1) * BLOCK
        rest = buf[off:min(be, len(buf))]
        if off % BLOCK and not any(rest) and be < len(buf):
            off = be; continue
        return off, expected


def nonzero_from(buf, at):
    return at < len(buf) and any(buf[at:])


def seg_rules(buf, nonce, end, expected, fr, only=None):
    """Per-segment checks after the walk. Returns {rule: reason or None}."""
    r = {}
    lost = [f for f in fr if f[3] == nonce and f[2] >= f[1] and f[1] > expected]
    d02 = f"D02-1 frame first {lost[0][1]} at {lost[0][0]}" if lost else None
    # today's distance check
    frm = (end + MAX_FLUSH + 7) & ~7
    dist = None
    if (only is None or "today" in only) and nonzero_from(buf, frm):
        for at in range(frm, len(buf), 8):
            if decode(buf, at):
                dist = f"2MiB: record at {at}"; break
    # K: any frame (from BLOCK) covering expected gives top; a valid record after end with lsn > top refuses
    cov = [f for f in fr if f[3] == nonce and f[1] <= expected <= f[2]]
    k = None
    if cov and (only is None or "K" in only):
        top = max(f[2] for f in cov)
        if nonzero_from(buf, end):
            for at in range(end, len(buf), 8):
                d = decode(buf, at)
                if d and d[0] > top:
                    k = f"K: record lsn {d[0]} > {top} at {at}"; break
    # C: first frame at >= end covering expected; any non-zero byte behind the block in which it ends refuses
    c = None
    closed = [f for f in fr if f[0] >= end and f[3] == nonce and f[1] <= expected <= f[2]]
    if closed:
        at = closed[0][0]
        after = -(-(at + FRAME) // BLOCK) * BLOCK
        if nonzero_from(buf, after):
            c = f"C: non-zero behind closing frame at {at} (from {after})"
    r["today"] = d02 or dist
    r["none"] = d02
    r["K"] = d02 or k
    r["C"] = d02 or c
    return r


def segments(sdir):
    out = []
    for p in glob.glob(f"{sdir}/*.wal"):
        n = os.path.basename(p)[:-4]
        try: out.append((int(n, 16), p))
        except ValueError: pass
    return sorted(out)


def verdicts(sdir, first_expected=1, only=None):
    """Rust-style scan of one stream directory. Header problems refuse in all rules alike."""
    rules = ("today", "none", "K", "C")
    expected = first_expected
    segs = segments(sdir)
    res = {k: None for k in rules}
    for i, (first, p) in enumerate(segs):
        buf = open(p, "rb").read()
        if len(buf) < BLOCK or buf[:8] != b"SNCWAL01" or u64(buf, 24) != first:
            if i + 1 == len(segs) and first == expected and not any(buf): break
            return {k: ("refused", f"bad header {p}") for k in rules}
        if first != expected:
            return {k: ("refused", f"gap/missing before {p}") for k in rules}
        nonce = u64(buf, 16)
        end, nxt = walk(buf, expected)
        fr = frames(buf)
        r = seg_rules(buf, nonce, end, nxt, fr, only)
        for k in rules:
            if res[k] is None and r[k]: res[k] = ("refused", f"{os.path.basename(p)}: {r[k]}")
        expected = nxt
    return {k: (v if v else ("ok", expected - 1)) for k, v in res.items()}


if __name__ == "__main__":
    for d in sys.argv[1:]:
        v = verdicts(f"{d}/wal/s000")
        print(d, " ".join(f"{k}:{a}{'' if a == 'ok' else ''}({b})" for k, (a, b) in v.items()))
