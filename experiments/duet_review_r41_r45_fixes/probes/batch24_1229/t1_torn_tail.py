#!/usr/bin/env python3
"""Duet 837b probe t1: torn tails after a checkpoint. WRITER (rust|cxx) runs with --checkpoint-s CKPT under net_bench
deposits and is SIGKILLed (healthy crash). Then, for each stream's newest segment, the log is zeroed from byte offset X
to the segment's end, for X stepped by 512 bytes (plus 24 random offsets) from 64 KiB before the end of its last record.
Each cut is classed by the lowest LSN it removes: above every image LSN of that stream's part, or not.
Each Rust build given starts each cut copy (start + SIGTERM only): started or refused, refusals by first words.
Usage: t1_torn_tail.py WT BUILD SHARDS CKPT SEED WRITER NAME=RSBIN..."""
import collections, glob, os, random, shutil, signal, struct, subprocess, sys, time
import importlib.util

spec = importlib.util.spec_from_file_location("d1", os.path.join(os.path.dirname(os.path.abspath(__file__)), "d1_damage.py"))
d1 = importlib.util.module_from_spec(spec)
WT, BUILD, SHARDS, CKPT, SEED, WRITER = sys.argv[1:7]
BINS = [a.split("=", 1) for a in sys.argv[7:]]
sys.argv = [sys.argv[0], WT, BUILD, "x", "x", SHARDS]
spec.loader.exec_module(d1)
rng = random.Random(int(SEED))
work = f"/tmp/duet837b/work/t1-{WRITER}-{SEED}"
shutil.rmtree(work, ignore_errors=True)
os.makedirs(work)
auth = d1.witness_state.Authority(BUILD, work)
log = open(f"{work}/server.log", "a")


def start(binary, d, extra=()):
    port = d1.free_ports(1, span=16)[0]
    p = subprocess.Popen([binary, "--shards", SHARDS, "--port", str(port), "--admin-port", str(port + 15), "--data-dir", d,
                          *extra, *auth.args], stdout=log, stderr=subprocess.STDOUT)
    if d1.serving(p, [port, port + 15]):
        return p, port
    p.kill(); p.wait()
    return None, port


def recs(path):
    """(offset, length, lsn, type) of each record of a segment, in order, to the first zero length."""
    b = open(path, "rb").read()
    out, o = [], d1.BLOCK
    while o + 56 <= len(b):
        n = struct.unpack_from("<I", b, o + 4)[0]
        if n == 0:
            if o % d1.BLOCK and any(b[o:o + (d1.BLOCK - o % d1.BLOCK)]):
                break
            nxt = o + (d1.BLOCK - o % d1.BLOCK if o % d1.BLOCK else d1.BLOCK)
            if nxt + 8 > len(b) or struct.unpack_from("<I", b, nxt + 4)[0] == 0:
                break
            o = nxt
            continue
        out.append((o, n, struct.unpack_from("<Q", b, o + 8)[0], struct.unpack_from("<H", b, o + 16)[0]))
        o += (n + 7) // 8 * 8
    return out


stats = collections.Counter()


def active(d):
    """The newest checkpoint dir with a manifest (one being written has none yet)."""
    return [c for c in sorted(glob.glob(f"{d}/ckpt/*")) if os.path.exists(f"{c}/manifest")][-1]

try:
    base = f"{work}/base"
    WR = BINS[0][1] if WRITER == "rust" else f"{BUILD}/snc_server"
    p, port = start(WR, base, ["--checkpoint-s", CKPT])
    nb = subprocess.Popen([f"{BUILD}/net_bench", "--port", str(port), "--threads", "2", "--objects", "3000", "--seconds", "8",
                           "--transfer", "0", "--depth", "64", "--reads", "20"], stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL)
    time.sleep(1.5 + rng.random() * 3)
    p.send_signal(signal.SIGKILL)
    p.wait()
    nb.wait()
    m = d1.Man(open(f"{active(base)}/manifest", "rb").read())
    for s in range(int(SHARDS)):
        body = open(f"{active(base)}/part-{s:03d}.ckpt", "rb").read()[d1.BLOCK:d1.BLOCK + m.part(s)[1]]
        mi = max([struct.unpack_from("<Q", r, 8)[0] for r in d1.records(body)] or [0])
        seg = d1.segs(base, s)[-1]
        rr = recs(seg)
        if not rr:
            continue
        end = rr[-1][0] + rr[-1][1]
        xs = sorted(set(list(range(max(d1.BLOCK, end - 65536), end, 512)) + [rng.randrange(max(d1.BLOCK, end - 65536), end)
                                                                             for _ in range(24)]))
        print(f"s{s:03d}: start {m.start[s]}, max image {mi}, newest segment {os.path.basename(seg)}, last lsn {rr[-1][2]}, "
              f"{len(xs)} cuts", flush=True)
        for x in xs:
            lost = [r[2] for r in rr if r[0] + r[1] > x and r[3] in (1, 2, 3)]
            if not lost:
                continue
            cls = "all lost above images" if min(lost) > mi else "loses LSN <= max image"
            stats[(s, cls, "cuts")] += 1
            for name, rs in BINS:
                d = f"{work}/c"
                shutil.rmtree(d, ignore_errors=True)
                shutil.copytree(base, d, symlinks=True)
                with open(f"{d}/wal/s{s:03d}/{os.path.basename(seg)}", "r+b") as f:
                    f.seek(x)
                    f.write(bytes(os.path.getsize(seg) - x))
                q, _ = start(rs, d)
                if q is None:
                    why = open(f"{work}/server.log").read().strip().splitlines()[-1]
                    key = "checkpoint was taken with the log up to" if "checkpoint was taken" in why else why.split(":")[1][:60] if ":" in why else why[:60]
                    stats[(s, cls, name, "REFUSED: " + key)] += 1
                else:
                    q.send_signal(signal.SIGTERM)
                    q.wait(60)
                    stats[(s, cls, name, "started")] += 1
finally:
    log.close()
    auth.stop()
for k, v in sorted(stats.items()):
    print(" | ".join(map(str, k)), ":", v)
