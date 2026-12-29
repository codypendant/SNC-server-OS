#!/usr/bin/env python3
"""Duet 834: the 'D acked flush damaged + tear' images of p2_head_sweep.py that the Rust head accepts short: which frames
survive. Same args as p2_head_sweep.py (re-runs its deterministic case list)."""
import sys
src = open(sys.argv[0].replace("p2_classify.py", "p2_head_sweep.py")).read()
exec(src[:src.index("count = 0")])
count = 1
for kind, zs, byte in cases():
    if kind != "D acked flush damaged + tear":
        continue
    img = bytearray(whole)
    for a, b in zs:
        img[a:b] = bytes(b - a)
    count = 1
    o = read(img)
    if o["head"].startswith("ok"):
        v = rc.verdicts(f"{d}/wal/s000", only={"C"})["C"]
        hit = lambda p: any(a <= p < b for a, b in zs)
        print("head", o["head"][:40], "| cxx", o["cxx"][:30], "| pyC", v[0], "| P close frame zeroed:", hit(PCLOSE),
              "F open zeroed:", hit(START), "F close zeroed:", hit(CLOSE), "| F bytes left:", sum(1 for x in img[START:END] if x))
shutil.rmtree(work)
