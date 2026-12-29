#!/usr/bin/env python3
"""Duet 837 probe d1: damaged and missing inputs of a checkpointed directory (made by d0_base.py with either engine).
Each case: a copy of BASE/base3 (or base2), one damage, then Rust and C++ each start a copy and every account of the
ack logs is read: REFUSED, or started with N bad accounts (acknowledged lost or out of bounds).
Usage: d1_damage.py WT BUILD RSBIN BASE SHARDS [CASE...]"""
import ctypes, re, glob, os, shutil, struct, subprocess, sys, time

WT, BUILD, RS, BASE, SHARDS = sys.argv[1:6]
ONLY = sys.argv[6:]
sys.path.insert(0, f"{WT}/tests")
sys.path.insert(0, f"{WT}/bench/durability")
import witness_state  # noqa
from ports import free_ports, serving  # noqa
from snc import bounds, judge, read_all  # noqa

_T = []
for i in range(256):
    c = i
    for _ in range(8):
        c = (c >> 1) ^ 0x82F63B78 if c & 1 else c >> 1
    _T.append(c)


def crc32c(b):
    c = 0xFFFFFFFF
    for x in b:
        c = _T[(c ^ x) & 0xFF] ^ (c >> 8)
    return c ^ 0xFFFFFFFF


_X = ctypes.CDLL("libxxhash.so.0")
_X.XXH3_64bits.restype = ctypes.c_uint64
_X.XXH3_64bits.argtypes = [ctypes.c_char_p, ctypes.c_size_t]


def xxh3(b):
    return _X.XXH3_64bits(bytes(b), len(b))


SLOTS, BLOCK = 4096, 4096
SPACING = 8192 + (4 << 20)


class Man:
    """Offsets of a manifest's fields."""
    def __init__(self, b):
        self.b = bytearray(b)
        o = 8 + 2 + 8 + 16
        self.n = struct.unpack_from("<H", b, o)[0]
        o += 2 + 4 + 2 + SLOTS * 2 + 4
        self.start_at = o
        self.start = list(struct.unpack_from(f"<{self.n}Q", b, o))
        o += 8 * self.n
        nt = struct.unpack_from("<I", b, o)[0]
        o += 4
        self.types = []
        for _ in range(nt):
            tid, ver, ln = struct.unpack_from("<IHH", b, o)
            self.types.append((o, tid, ver, ln))
            o += 8 + ln
        o += 4
        self.parts_at = o  # each: u16 stream, u64 objects, bytes, digest

    def part(self, s):
        return list(struct.unpack_from("<QQQ", self.b, self.parts_at + s * 26 + 2))

    def set_part(self, s, objects, nbytes, digest):
        struct.pack_into("<QQQ", self.b, self.parts_at + s * 26 + 2, objects, nbytes, digest)

    def fixed(self):
        body = self.b[:-4]
        return bytes(body) + struct.pack("<I", crc32c(body))


def ckpt_dir(d):
    return sorted(glob.glob(f"{d}/ckpt/*"))[-1]


def flip(path, at):
    with open(path, "r+b") as f:
        f.seek(at)
        x = f.read(1)
        f.seek(at)
        f.write(bytes([x[0] ^ 0x40]))


def records(body):
    out, o = [], 0
    while o < len(body):
        n = struct.unpack_from("<I", body, o + 4)[0]
        out.append(bytes(body[o:o + n]))
        o += n
    return out


def man_edit(d, fn):
    p = f"{ckpt_dir(d)}/manifest"
    m = Man(open(p, "rb").read())
    fn(m)
    open(p, "wb").write(m.fixed())


def segs(d, s):
    return sorted(glob.glob(f"{d}/wal/s{s:03d}/*.wal"))


def seg_holding(d, s, lsn):
    return [p for p in segs(d, s) if int(os.path.basename(p)[:16], 16) <= lsn][-1]


def copy_stream(src, dst, s_from, s_to):
    """Stream s_from of src as stream s_to of dst, with each header's stream field and CRC changed."""
    os.makedirs(f"{dst}/wal/s{s_to:03d}")
    for p in segs(src, s_from):
        b = bytearray(open(p, "rb").read())
        struct.pack_into("<H", b, 10, s_to)
        struct.pack_into("<I", b, 12, 0)
        struct.pack_into("<I", b, 12, crc32c(bytes(b[:48])))
        open(f"{dst}/wal/s{s_to:03d}/{os.path.basename(p)}", "wb").write(b)


def owner_move(d):
    """The first record of part-001 appended to part-000; manifest counts, sizes and digests made to match."""
    c = ckpt_dir(d)
    p0, p1 = open(f"{c}/part-000.ckpt", "rb").read(), open(f"{c}/part-001.ckpt", "rb").read()
    r1 = records(p1[BLOCK:])
    b0 = p0[BLOCK:] + r1[0]
    b1 = b"".join(r1[1:])
    open(f"{c}/part-000.ckpt", "wb").write(p0[:BLOCK] + b0)
    open(f"{c}/part-001.ckpt", "wb").write(p1[:BLOCK] + b1)

    def fn(m):
        o0, _, _ = m.part(0)
        o1, _, _ = m.part(1)
        m.set_part(0, o0 + 1, len(b0), xxh3(b0))
        m.set_part(1, o1 - 1, len(b1), xxh3(b1))
    man_edit(d, fn)


def zero_from_lsn(path, lsn):
    """Zero the segment from the record with this LSN on (stops at first non-record)."""
    b = bytearray(open(path, "rb").read())
    o = BLOCK
    while o + 56 <= len(b):
        n = struct.unpack_from("<I", b, o + 4)[0]
        if n == 0:
            o += BLOCK - o % BLOCK if o % BLOCK else BLOCK
            continue
        l = struct.unpack_from("<Q", b, o + 8)[0]
        if l >= lsn and struct.unpack_from("<H", b, o + 16)[0] in (1, 2, 3):
            b[o:] = bytes(len(b) - o)
            open(path, "wb").write(b)
            return l
        o += (n + 7) // 8 * 8
    return None


def sb_flip(d, name, slot):
    flip(f"{d}/{name}", slot * SPACING + 40)


def cases(base):
    m = Man(open(f"{ckpt_dir(base + '/base3')}/manifest", "rb").read())
    st0 = m.start[0]
    print("start_lsn", [hex(x) for x in m.start], "s000 segments", [os.path.basename(p)[:16].lstrip("0") for p in segs(base + "/base3", 0)], flush=True)
    yield "control", "base3", lambda d: None
    yield "part0 header byte", "base3", lambda d: flip(f"{ckpt_dir(d)}/part-000.ckpt", 20)
    yield "part0 body byte", "base3", lambda d: flip(f"{ckpt_dir(d)}/part-000.ckpt", BLOCK + 3000)
    yield "part0 last byte", "base3", lambda d: flip(f"{ckpt_dir(d)}/part-000.ckpt", os.path.getsize(f"{ckpt_dir(d)}/part-000.ckpt") - 1)
    yield "part1 truncated 100", "base3", lambda d: os.truncate(f"{ckpt_dir(d)}/part-001.ckpt", os.path.getsize(f"{ckpt_dir(d)}/part-001.ckpt") - 100)
    yield "part1 truncated to header", "base3", lambda d: os.truncate(f"{ckpt_dir(d)}/part-001.ckpt", BLOCK)
    yield "part1 deleted", "base3", lambda d: os.remove(f"{ckpt_dir(d)}/part-001.ckpt")
    yield "part0 = part1 file", "base3", lambda d: shutil.copy(f"{ckpt_dir(d)}/part-001.ckpt", f"{ckpt_dir(d)}/part-000.ckpt")
    yield "manifest deleted", "base3", lambda d: os.remove(f"{ckpt_dir(d)}/manifest")
    yield "manifest byte (no crc fix)", "base3", lambda d: flip(f"{ckpt_dir(d)}/manifest", 300)
    yield "manifest objects+1 (crc fixed)", "base3", lambda d: man_edit(d, lambda m: m.set_part(0, m.part(0)[0] + 1, *m.part(0)[1:]))
    yield "manifest digest (crc fixed)", "base3", lambda d: man_edit(d, lambda m: m.set_part(0, m.part(0)[0], m.part(0)[1], m.part(0)[2] ^ 1))
    yield "manifest bytes-1 (crc fixed)", "base3", lambda d: man_edit(d, lambda m: m.set_part(0, m.part(0)[0], m.part(0)[1] - 1, m.part(0)[2]))
    yield "manifest type name (crc fixed)", "base3", lambda d: man_edit(d, lambda m: m.b.__setitem__(m.types[0][0] + 8, m.b[m.types[0][0] + 8] ^ 0x20))
    yield "manifest start_lsn0 -1000 (crc fixed)", "base3", lambda d: man_edit(d, lambda m: struct.pack_into("<Q", m.b, m.start_at, max(1, m.start[0] - 1000)))
    yield "manifest start_lsn0 +1000 (crc fixed)", "base3", lambda d: man_edit(d, lambda m: struct.pack_into("<Q", m.b, m.start_at, m.start[0] + 1000))
    yield "owner: record of part1 moved into part0 (all sums fixed)", "base3", owner_move
    yield "stale manifest of base1 checkpoint", "base3", lambda d: shutil.copy(f"{ckpt_dir(base + '/base1')}/manifest", f"{ckpt_dir(d)}/manifest")
    yield "checkpoint dir deleted", "base3", lambda d: shutil.rmtree(ckpt_dir(d))
    for f in ("superblock.a", "superblock.b"):
        for slot in (0, 1):
            yield f"{f} slot {slot} damaged", "base3", lambda d, f=f, slot=slot: sb_flip(d, f, slot)
        yield f"{f} both slots damaged", "base3", lambda d, f=f: (sb_flip(d, f, 0), sb_flip(d, f, 1))
    yield "both superblock files damaged", "base3", lambda d: [sb_flip(d, f, s) for f in ("superblock.a", "superblock.b") for s in (0, 1)]
    yield "superblock.b deleted", "base3", lambda d: os.remove(f"{d}/superblock.b")
    # the log against the checkpoint's start
    yield "s000: segment holding start_lsn deleted (older remains)", "base3", lambda d: os.remove(seg_holding(d, 0, st0))
    yield "s000: all segments <= start_lsn deleted (rule E)", "base3", lambda d: [os.remove(p) for p in segs(d, 0) if int(os.path.basename(p)[:16], 16) <= st0]
    yield "s000: segment holding start_lsn and all later deleted", "base3", lambda d: [os.remove(p) for p in segs(d, 0) if int(os.path.basename(p)[:16], 16) >= int(os.path.basename(seg_holding(d, 0, st0))[:16], 16)]
    yield "s000: log zeroed from start_lsn-50, later segments deleted", "base3", lambda d: ([os.remove(p) for p in segs(d, 0) if p > seg_holding(d, 0, st0)], zero_from_lsn(seg_holding(d, 0, st0), st0 - 50))
    yield "s000: log zeroed from start_lsn, later segments deleted (S2-5 limit)", "base3", lambda d: ([os.remove(p) for p in segs(d, 0) if p > seg_holding(d, 0, st0)], zero_from_lsn(seg_holding(d, 0, st0), st0))
    yield "s000: only newest segment deleted (S2-5 limit)", "base3", lambda d: os.remove(segs(d, 0)[-1])
    yield "s000: oldest segment deleted (below start)", "base3", lambda d: os.remove(segs(d, 0)[0])
    yield "s000: wal/s000 dir deleted", "base3", lambda d: shutil.rmtree(f"{d}/wal/s000")
    # rule L
    n = int(SHARDS)
    yield f"leftover s{n:03d} = own s001 (agrees)", "base3", lambda d: copy_stream(d, d, 1, n)
    yield f"leftover s{n:03d} = s001 of base2 (older, agrees)", "base3", lambda d: copy_stream(base + "/base2", d, 1, n)
    yield f"leftover s{n:03d} = s001 of base3 into base2 (newer: disagrees)", "base2", lambda d: copy_stream(base + "/base3", d, 1, n)
    yield f"leftover s{n:03d} = own s001, middle segment gone (gap)", "base3", lambda d: (copy_stream(d, d, 1, n), os.remove(segs(d, n)[1]))
    yield f"leftover s{n:03d} = own s001, oldest segment gone", "base3", lambda d: (copy_stream(d, d, 1, n), os.remove(segs(d, n)[0]))
    yield f"leftover s{n:03d} empty dir", "base3", lambda d: os.makedirs(f"{d}/wal/s{n:03d}")
    yield f"leftover s{n:03d} = own s000 (records of the wrong owner, agree)", "base3", lambda d: copy_stream(d, d, 0, n)


HUNG = []


def start_check(binary, d, auth, log, accs):
    port = free_ports(1, span=16)[0]
    p = subprocess.Popen([binary, "--shards", SHARDS, "--port", str(port), "--admin-port", str(port + 15), "--data-dir", d, *auth.args],
                         stdout=log, stderr=subprocess.STDOUT)
    if not serving(p, [port, port + 15]):
        p.kill()
        p.wait()
        return None
    try:
        nbad = 0
        for acc, total in accs:
            try:
                got = read_all(port, sorted(acc))
            except (TimeoutError, RuntimeError) as e:
                HUNG.append(f"read failed: {e!r}")
                return -1
            nbad += len(judge(acc, total, got, 1000))
        return nbad
    finally:
        p.terminate()
        try:
            p.wait(30)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
            HUNG.append("did not stop within 30 s of SIGTERM")


def main():
    work = f"/tmp/duet837b/work/d1-{os.path.basename(BASE)}"
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    st = glob.glob(f"{BASE}/authority-*.state")[0]
    port = int(re.search(r"authority-(\d+)\.state", st).group(1))
    shutil.copy(st, f"{work}/authority-{port}.state")
    auth = witness_state.Authority(BUILD, work, port)
    far = time.time_ns() + 10**18
    accs = {}
    for k in ("base2", "base3"):
        runs = 2 if k == "base2" else 3
        accs[k] = [bounds(f"{BASE}/acks{r}", far, far, 1000, far)[:2] for r in range(1, runs + 1)]
    try:
        for name, src, dmg in cases(BASE):
            if ONLY and not any(o in name for o in ONLY):
                continue
            res = []
            for eng, binary in (("Rust", RS), ("C++", f"{BUILD}/snc_server")):
                d = f"{work}/{eng}"
                shutil.rmtree(d, ignore_errors=True)
                shutil.copytree(f"{BASE}/{src}", d, symlinks=True)
                try:
                    dmg(d)
                except Exception as e:  # noqa
                    res.append(f"{eng}: damage failed {e!r}")
                    continue
                before = {p: os.path.getsize(p) for p in glob.glob(f"{d}/**", recursive=True) if os.path.isfile(p)}
                lp = f"{work}/{eng}.log"
                with open(lp, "w") as log:
                    r = start_check(binary, d, auth, log, accs[src])
                why = [l.strip() for l in open(lp) if l.strip()][-1:] if r is None else []
                after = {p for p in glob.glob(f"{d}/**", recursive=True) if os.path.isfile(p)}
                gone = [os.path.relpath(p, d) for p in before if p not in after]
                txt = "REFUSED" if r is None else f"started, bad={r}"
                if HUNG:
                    txt += f", {HUNG}"
                    HUNG.clear()
                if r is None and gone:
                    txt += f", files removed: {gone[:3]}"
                if r is not None and any("/wal/s" + f"{int(SHARDS):03d}" in p for p in gone):
                    txt += ", leftover removed"
                res.append(f"{eng}: {txt}" + (f" [{why[0][:150]}]" if why else ""))
            print(f"{name}\n    " + "\n    ".join(res), flush=True)
    finally:
        auth.stop()


if __name__ == "__main__":
    main()
