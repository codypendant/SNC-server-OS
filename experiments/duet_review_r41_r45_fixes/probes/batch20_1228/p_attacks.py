#!/usr/bin/env python3
"""Duet probe (PR 827 rev 3): rule C under attack. Each case patches the stream-0 segment of a copy of a base
directory in place, asks every reader, then restores the bytes.

Readers: C++ (`big_flush read`, today's C++), RustC (read_log built with closing_frame.patch = rule C as proposed),
pyC / pyK (rulec_check.py: rule C and Duet's check K, both with D02-1).

Usage: p_attacks.py SET BASE_DIR OUT_TXT [args]
  SET = live  BASE START END ACKED PREV         (real C++ server log; T = [START, END), P = [PREV, START))
  SET = small BASE                              (big_flush 4.89 MiB log; offsets found from frames)
"""
import collections, glob, os, random, shutil, struct, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rulec_check as rc

BLOCK, FRAME = 4096, 72
CPP = ["/tmp/duet827c/bin/big_flush", "read"]
RUSTC = ["/tmp/duet827c/rs/rust/target/release/examples/read_log"]
WORK = "/tmp/duet827c/work"


class Reader:
    def __init__(self, cmd):
        self.p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)

    def ask(self, d):
        self.p.stdin.write(d + "\n"); self.p.stdin.flush()
        return self.p.stdout.readline().strip()


def word(out, acked):
    if not out.startswith("ok"): return "refuse"
    return "accept" if int(out.split()[1]) >= acked else "accept-SHORT"


def pyword(v, acked):
    if v[0] != "ok": return "refuse"
    return "accept" if v[1] >= acked else "accept-SHORT"


class Bench:
    def __init__(self, base, tag, py_every=1, use_k=True):
        self.d = f"{WORK}/{tag}"
        shutil.rmtree(self.d, ignore_errors=True); shutil.copytree(base, self.d)
        self.wal = sorted(glob.glob(f"{self.d}/wal/s000/*.wal"))[0]
        self.orig = open(self.wal, "rb").read()
        self.cpp, self.rust = Reader(CPP), Reader(RUSTC)
        self.py_every, self.use_k, self.n = py_every, use_k, 0
        self.tab = collections.defaultdict(collections.Counter)
        self.lines = []

    def case(self, kind, patches, acked, expect, extra=None, py=None):
        """patches: [(offset, bytes)]. expect: 'accept' or 'refuse' (or 'either')."""
        with open(self.wal, "r+b") as f:
            for at, b in patches:
                f.seek(at); f.write(b)
        if extra: extra(self.d)
        res = {"C++": word(self.cpp.ask(self.d), acked), "RustC": word(self.rust.ask(self.d), acked)}
        self.n += 1
        if py or (py is None and self.n % self.py_every == 0):
            v = rc.verdicts(f"{self.d}/wal/s000", only=None if self.use_k else ("C",))
            res["pyC"] = pyword(v["C"], acked)
            if self.use_k: res["pyK"] = pyword(v["K"], acked)
        with open(self.wal, "r+b") as f:
            for at, b in patches:
                f.seek(at); f.write(self.orig[at:at + len(b)])
        for k, w in res.items():
            ok = expect == "either" or (w == expect)
            self.tab[kind][k, w + ("" if ok else "!UNEXPECTED")] += 1
        return res

    def report(self, out, title):
        with open(out, "a") as f:
            f.write(f"== {title}\n")
            for kind, c in self.tab.items():
                f.write(f"{kind:70} " + "  ".join(f"{n}:{w} {v}" for (n, w), v in sorted(c.items())) + "\n")
        self.tab.clear()

    def close(self):
        for r in (self.cpp, self.rust):
            r.p.stdin.close(); r.p.wait()
        shutil.rmtree(self.d)


def zeros(a, b): return (a, bytes(b - a))


def make_record(lsn, payload=b"x" * 8, rtype=2, flags=0):
    pl = len(payload); total = (56 + pl + 7) & ~7
    h = bytearray(total)
    struct.pack_into("<IIQHHI16sQHHI", h, 0, 0, total, lsn, rtype, flags, 7, b"\1" * 16, 1, 1, 0, pl)
    h[56:56 + pl] = payload
    struct.pack_into("<I", h, 0, rc.crc(h[4:]))
    return bytes(h)


def attacks(bench, START, END, ACKED, PREV, TFIRST, TLAST, sweep_step, sector_span):
    """START/END: byte range of the in-flight flush T (END block-aligned); PREV: start of the acked flush P."""
    o = bench.orig
    fr = [f for f in rc.frames(o) if f[0] >= START and f[0] < END]
    t_open, t_close = fr[0][0], fr[-1][0]
    pfr = [f for f in rc.frames(o) if PREV <= f[0] < START]
    p_close = pfr[-1][0]
    blocks = range(START // BLOCK, END // BLOCK)
    # 1. healthy tears at every block (step) of T
    for b in blocks[::sweep_step]:
        bench.case("H sweep: cut off from block", [zeros(b * BLOCK, END)], ACKED, "accept")
        bench.case("H sweep: one block missing", [zeros(b * BLOCK, b * BLOCK + BLOCK)], ACKED, "accept")
        bench.case("H sweep: only the end (blocks before b missing)", [zeros(START, b * BLOCK)], ACKED, "accept")
    # 512-byte tears around both frames of T
    for at in range(max(START, t_close - sector_span), END, 512):
        bench.case("H sectors near T's closing frame: cut at", [zeros(at, END)], ACKED, "accept", py=True)
        bench.case("H sectors near T's closing frame: one sector missing", [zeros(at, at + 512)], ACKED, "accept", py=True)
    for at in range(START, START + sector_span, 512):
        bench.case("H sectors near T's opening frame: cut at", [zeros(at, END)], ACKED, "accept", py=True)
        bench.case("H sectors near T's opening frame: start missing up to", [zeros(START, at + 512)], ACKED, "accept", py=True)
    # 2. a valid record placed after the end of a healthy torn log (one middle block of T missing)
    mid = (START // BLOCK + (END - START) // BLOCK // 2) * BLOCK
    hole = zeros(mid, mid + BLOCK)
    walk_end, e = rc.walk(o[:mid] + bytes(BLOCK) + o[mid + BLOCK:], 1)
    for name, lsn in (("= T.last", TLAST), ("= T.last+1", TLAST + 1), ("= e (end)", e), ("= e+1", e + 1), ("= 2^30", 1 << 30)):
        r = make_record(lsn)
        bench.case(f"R record lsn {name}, inside the hole (before T's closing frame)", [hole, (mid + 64, r)], ACKED, "either", py=True)
        bench.case(f"R record lsn {name}, behind T's closing block", [hole, (END, r)], ACKED, "either", py=True)
    # 3. damage: what C misses and K catches, and the reverse
    psec = PREV + ((START - PREV) // 2 // 512) * 512
    pdmg = zeros(psec, psec + 512)
    plast = (p_close // BLOCK) * BLOCK
    tframes = [zeros(t_open, t_open + FRAME), zeros(t_close, t_close + FRAME)]
    bench.case("D P sector damaged, T whole", [pdmg], ACKED, "refuse", py=True)
    bench.case("D P sector damaged, T's frames zeroed, T records intact", [pdmg, *tframes], ACKED, "refuse", py=True)
    bench.case("D P's last block (tail records + closing frame) zeroed, T whole", [zeros(plast, START)], ACKED, "refuse", py=True)
    bench.case("D P's last block zeroed AND T's frames zeroed, T records intact", [zeros(plast, START), *tframes], ACKED, "refuse", py=True)
    bench.case("D P's closing frame only zeroed (records intact) + T frames zeroed", [zeros(p_close, p_close + FRAME), *tframes], ACKED, "accept", py=True)
    frag = (START + BLOCK, o[t_open + FRAME:t_open + FRAME + 32])  # the first 32 bytes of a record header: no whole record, no frame
    bench.case("D P sector damaged, T = only a 32-byte fragment", [pdmg, zeros(START, END), frag], ACKED, "refuse", py=True)
    bench.case("D P sector damaged, nothing of T (stated limit)", [pdmg, zeros(START, END)], ACKED, "refuse", py=True)
    # 4. zero-filled tail / truncated file, spare.tmp, reused (pre-written) segment
    bench.case("Z healthy, T complete, rest of segment zero", [], ACKED, "accept", py=True)
    def trunc(at):
        def f(d):
            os.truncate(bench.wal, at)
        return f
    for name, at in (("right behind T", END), ("inside T, past its middle", mid), ("right behind T's closing frame bytes", t_close + FRAME)):
        bench.case(f"Z file truncated {name} (then T zeroed from its middle)", [zeros(mid, END)], ACKED, "accept", extra=trunc(at), py=True)
        with open(bench.wal, "r+b") as f:
            f.truncate(len(o)); f.seek(at); f.write(o[at:])
    spare = f"{bench.d}/wal/s000/spare.tmp"
    def add_spare(content):
        def f(d):
            open(spare, "wb").write(content)
        return f
    hdr = bytearray(o[:BLOCK]); struct.pack_into("<Q", hdr, 24, TLAST + 1)
    hdr[12:16] = b"\0" * 4; crcv = rc.crc(bytes(hdr[:48])); struct.pack_into("<I", hdr, 12, crcv)
    bench.case("S spare.tmp all zero, T torn mid", [zeros(mid, mid + BLOCK)], ACKED, "accept", extra=add_spare(bytes(1 << 20)), py=True)
    bench.case("S spare.tmp with a header for the next LSN, T torn mid", [zeros(mid, mid + BLOCK)], ACKED, "either", extra=add_spare(bytes(hdr) + bytes(1 << 20)), py=True)
    bench.case("S spare.tmp holding T's bytes, no header (data)", [zeros(mid, mid + BLOCK)], ACKED, "either", extra=add_spare(bytes(BLOCK) + o[START:START + (1 << 20)]), py=True)
    os.path.exists(spare) and os.remove(spare)
    stale = o[BLOCK:BLOCK + (1 << 20)]  # an older use of a segment: records and frames under the old nonce
    if END + len(stale) <= len(o):
        bench.case("U reused segment: old bytes behind T, T torn mid", [zeros(mid, mid + BLOCK), (END + BLOCK, stale)], ACKED, "either", py=True)
        bench.case("U reused segment: old bytes behind T, T whole", [(END + BLOCK, stale)], ACKED, "either", py=True)


def main():
    s, base, out = sys.argv[1], sys.argv[2], sys.argv[3]
    if s == "live":
        START, END, ACKED, PREV = map(int, sys.argv[4:8])
        b = Bench(base, "live", py_every=16, use_k=False)
        o = b.orig
        tf = [f for f in rc.frames(o) if START <= f[0] < END]
        attacks(b, START, END, ACKED, PREV, tf[0][1], tf[0][2], sweep_step=4, sector_span=16384)
        b.report(out, f"live C++ log: T [{START},{END}) {(END-START)/2**20:.2f} MiB LSN {tf[0][1]}..{tf[0][2]}, P from {PREV}, acked {ACKED}")
        # Duet's p2 categories (seed 827) on this log
        rng = random.Random(827); SEC = 512; W = 2 << 20
        units = [(a, min(a + W, END)) for a in range(START, END, W)]
        for _ in range(30):
            at = START + rng.randrange((END - START) // SEC) * SEC
            if at % 4096 == 0: at += SEC
            b.case("p2 cut at a 512-byte sector", [zeros(at, END)], ACKED, "accept", py=True)
        for _ in range(30):
            at = START + rng.randrange((END - START) // SEC) * SEC
            b.case("p2 one sector missing", [zeros(at, at + SEC)], ACKED, "accept", py=True)
        for _ in range(60):
            z = []
            for a, c in units:
                r = rng.random()
                if r < 0.33: z.append(zeros(a, c))
                elif r < 0.66: z.append(zeros(a + rng.randrange((c - a) // SEC) * SEC, c))
            b.case("p2 2 MiB write units, each none/prefix/all", z, ACKED, "accept", py=True)
        b.case("p2 whole", [], ACKED, "accept", py=True)
        b.case("p2 none", [zeros(START, END)], ACKED, "accept", py=True)
        for _ in range(30):
            at = PREV + rng.randrange((START - PREV) // SEC) * SEC
            z = [zeros(at, at + SEC)] + [zeros(a, c) for a, c in units if rng.random() < 0.5]
            b.case("p2 CONTROL acked flush damaged + tear", z, ACKED, "refuse", py=True)
        for _ in range(30):
            at = PREV + rng.randrange((START - PREV) // SEC) * SEC
            b.case("p2 CONTROL acked damaged, T frames' blocks gone", [zeros(at, at + SEC), zeros(START, START + 4096), zeros(END - 4096, END)], ACKED, "refuse", py=True)
        b.report(out, "Duet p2 categories (seed 827) on this log")
        b.close()
    else:
        b = Bench(base, "small", py_every=4)
        o = b.orig
        fr = rc.frames(o)
        # two flushes: P = first, T = second
        PREV = fr[0][0]; START = fr[2][0]; tc = fr[-1][0]; END = -(-(tc + FRAME) // BLOCK) * BLOCK
        attacks(b, START, END, fr[0][2], PREV, fr[2][1], fr[2][2], sweep_step=1, sector_span=8192)
        b.report(out, f"big_flush log ({os.path.basename(base)}): T [{START},{END}) {(END-START)/2**20:.2f} MiB, P [{PREV},{START}), acked {fr[0][2]}")
        b.close()


if __name__ == "__main__":
    main()
