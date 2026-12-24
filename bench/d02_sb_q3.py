#!/usr/bin/env python3
"""Amended Q3 of docs/r640/D02_SB_SPACING.md (Amendment 1): reads the card's placement.txt (filefrag -v -b1 of
superblock.a and superblock.b per space) and judges each generation's pair. Usage: d02_sb_q3.py placement.txt"""
import re
import sys

M, SLOT = 4202496, 8192
REFUSED = {"unknown_loc", "delalloc", "encoded", "not_aligned", "inline", "shared"}
EXTENT = re.compile(r"^[ \t]*\d+:[ \t]+(\d+)\.\.[ \t]*(\d+):[ \t]+(\d+)\.\.[ \t]*(\d+):[ \t]+\d+:[ \t]*(?:\d+:)?[ \t]*(.*)$", re.M)


def slot_start(ext, off):
    """Device offset of the slot at file offset off, or a reason it is not one contiguous mapped range."""
    pos, start, nxt = off, None, None
    while pos < off + SLOT:
        hit = [e for e in ext if e[0] <= pos <= e[1]]
        if not hit:
            return None, f"no device blocks at file offset {pos}"
        lo, hi, plo, flags = hit[-1]
        bad = REFUSED & set(flags)
        if bad:
            return None, f"extent flagged {','.join(sorted(bad))}"
        dev = plo + pos - lo
        if start is None:
            start = dev
        elif dev != nxt:
            return None, "split on the device"
        end = min(off + SLOT, hi + 1)
        nxt, pos = dev + end - pos, end
    return start, None


def judge(text):
    ok, spaces = True, {}
    for m in re.finditer(r"(?m)^== space (\d+) superblock\.([ab])\n(.*?)(?=^== |\Z)", text, re.S):
        ext = [(int(a), int(b), int(c), [f for f in re.split(r"[,\s]+", fl.strip()) if f])
               for a, b, c, _, fl in EXTENT.findall(m.group(3))]
        for k in (0, 1):
            dev, why = slot_start(ext, k * M)
            if why:
                print(f"space {m.group(1)} superblock.{m.group(2)} slot @{k * M}: {why}")
                ok = False
            spaces.setdefault(m.group(1), {})[(m.group(2), k)] = dev
    for s, at in sorted(spaces.items(), key=lambda x: int(x[0])):
        if len(at) != 4 or None in at.values():
            ok = False
            continue
        gaps = [abs(at[("a", k)] - at[("b", k)]) for k in (0, 1)]
        print(f"space {s}: generation pairs at file offset 0 and {M}: distances {gaps[0]} and {gaps[1]}")
        ok &= min(gaps) >= M
    ok &= len(spaces) == 5
    print("Q3 (amended)", "PASS" if ok else "FAIL")
    return ok


if __name__ == "__main__":
    sys.exit(0 if judge(open(sys.argv[1]).read()) else 1)
