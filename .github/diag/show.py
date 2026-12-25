import glob, os, sys
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "tests"))
sys.argv = ["x", "build"]
import test_afr_r33 as t
for d in sorted(glob.glob("/tmp/t11diag/fail-*")):
    print("=====", d)
    print(open(f"{d}/info.txt").read()[:6000])
    for name in sorted(os.listdir(d)):
        if name.endswith(".wal"):
            b = open(f"{d}/{name}", "rb").read()
            print(name, "nonzero blocks:", [i for i in range(len(b) // 4096) if any(b[i * 4096:(i + 1) * 4096])])
    for k in ("pre", "post"):
        for f in glob.glob(f"{d}/{k}-*.wal"):
            now = f"{d}/sdir/wal/s000/{os.path.basename(f)[len(k) + 1:]}"
            if os.path.exists(now):
                a, b = open(f, "rb").read(), open(now, "rb").read()
                diff = [i for i in range(min(len(a), len(b))) if a[i] != b[i]]
                print(f"{k} vs after-failure {os.path.basename(now)}: {len(diff)} bytes differ", diff[:4], diff[-4:])
    for f in sorted(glob.glob(f"{d}/sdir/wal/s000/*.wal")) + sorted(glob.glob(f"{d}/p*.wal")):
        b = open(f, "rb").read()
        print("hex", f)
        for blk in range(1, len(b) // 4096):
            if any(b[blk * 4096:(blk + 1) * 4096]):
                last = max(i for i in range(blk * 4096, (blk + 1) * 4096) if b[i])
                print(f" block {blk} last nonzero {last}")
                print(b[blk * 4096:last + 1].hex())
