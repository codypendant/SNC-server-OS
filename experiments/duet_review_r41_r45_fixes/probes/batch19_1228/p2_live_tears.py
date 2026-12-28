"""Duet probe p2: tears of a REAL C++ server's 15 MiB flush (live_dir from p1) at 512-byte granularity and by its 2 MiB write units.
Readers: C++ scan_stream (big_flush read), Rust wal::scan, Rust without the 2 MiB window. Usage: p2 DIR BIGSTART BIGEND ACKED_LAST PREVSTART"""
import collections, random, shutil, subprocess, sys, tempfile, glob
SRC, START, END, ACKED, PREV = sys.argv[1], *map(int, sys.argv[2:6])
R = {"C++": "/tmp/duet827/bin/big_flush read", "Rust": "/tmp/duet827/bin/read_log", "Rust-nowin": "env DUET_NOWIN=1 /tmp/duet827/bin/read_log_env", "Rust-nowin+K": "env DUET_NOWIN=1 DUET_KRULE=1 /tmp/duet827/bin/read_log_env"}
rng = random.Random(827); SEC = 512; W = 2 << 20
work = tempfile.mkdtemp(dir="/tmp/duet827", prefix="p2-"); d = f"{work}/d"; shutil.copytree(SRC, d)
wal = sorted(glob.glob(f"{d}/wal/s000/*.wal"))[0]
whole = open(wal, "rb").read()
def cases():
    yield "whole", []
    yield "none", [(START, END)]
    for _ in range(30):
        at = START + rng.randrange((END - START) // SEC) * SEC
        if at % 4096 == 0: at += SEC
        yield "cut at a 512-byte sector", [(at, END)]
    for _ in range(30):
        at = START + rng.randrange((END - START) // SEC) * SEC
        yield "one sector missing", [(at, at + SEC)]
    units = [(a, min(a + W, END)) for a in range(START, END, W)]
    for _ in range(60):
        z = []
        for a, b in units:
            r = rng.random()
            if r < 0.33: z.append((a, b))
            elif r < 0.66: z.append((a + rng.randrange((b - a) // SEC) * SEC, b))
        yield "2 MiB write units, each none/prefix/all", z
    for _ in range(30):
        at = PREV + rng.randrange((START - PREV) // SEC) * SEC
        z = [(at, at + SEC)]
        for a, b in units:
            if rng.random() < 0.5: z.append((a, b))
        yield "CONTROL acked flush damaged + tear", z
    for _ in range(30):
        at = PREV + rng.randrange((START - PREV) // SEC) * SEC
        # damage in the acked flush, and every frame of the last flush lost (its two frames)
        yield "CONTROL acked damaged, last flush frames gone, records intact", [(at, at + SEC), (START, START + 4096), (END - 4096, END)]
tab = collections.defaultdict(collections.Counter); lossy = collections.Counter()
for kind, zs in cases():
    img = bytearray(whole)
    for a, b in zs: img[a:b] = bytes(b - a)
    open(wal, "r+b").write(img)
    for n, c in R.items():
        out = subprocess.run(c.split(), input=d + "\n", capture_output=True, text=True).stdout.strip()
        w = out.split()[0] if out else "error"
        if w == "ok":
            last = int(out.split()[1])
            w = "ok-full" if last >= ACKED else "ok-SHORT(last %s)" % ("<acked")
        tab[kind][n, w] += 1
for k, c in tab.items():
    print(f"{k:62}", "  ".join(f"{n}:{w} {v}" for (n, w), v in sorted(c.items())))
shutil.rmtree(work)
