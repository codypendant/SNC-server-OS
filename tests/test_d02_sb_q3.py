"""bench/d02_sb_q3.py, the amended Q3 checker of docs/r640/D02_SB_SPACING.md, on filefrag text shaped like the
2026-12-23 R640 evidence (branch r640-d02-sb-spacing 32099df7, space 1's offsets)."""
import contextlib
import io
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "bench"))
import d02_sb_q3 as q3  # noqa: E402

M, S = q3.M, q3.SLOT
A, B = 117490843648, 117499232256  # space 1: a and b slot 0; each file's slot 1 is M further on


def lines(extents):
    out = " ext:     logical_offset:        physical_offset: length:   expected: flags:\n"
    for i, (lo, n, dev, flags) in enumerate(extents):
        out += f"{i:4}: {lo:8}..{lo + n - 1:8}: {dev:12}..{dev + n - 1:12}: {n:6}:             {flags}\n"
    return out


def whole(dev, flags=""):
    return [(0, S, dev, flags), (M, S, dev + M, "last")]


def text(a=None, b=None, spaces=5):
    t = ""
    for s in range(1, spaces + 1):
        t += f"== space {s} superblock.a\n" + lines(a if a and s == 1 else whole(A))
        t += f"== space {s} superblock.b\n" + lines(b if b and s == 1 else whole(B))
    return t


def judged(**kw):
    with contextlib.redirect_stdout(io.StringIO()):
        return q3.judge(text(**kw))


assert judged()  # the R640 shape: cross-generation slots 4,186,112 apart, generation pairs 8,388,608 apart
assert judged(b=whole(A + M))
assert not judged(b=whole(A + M - 4096))
assert not judged(b=[(0, S, B, ""), (M, S, A + M + 4096, "last")])  # too close in generation 2 only
half = S // 2
assert judged(b=[(0, half, B, ""), (half, half, B + half, ""), (M, S, B + M, "last")])  # split, adjacent
assert not judged(b=[(0, half, B, ""), (half, half, B + S, ""), (M, S, B + M, "last")])  # split on the device
assert not judged(b=[(0, S, B, ""), (M, half, B + M, "last")])  # half a slot unmapped (sparse)
assert not judged(b=[(0, S, B, "")])
assert judged(b=whole(B, "unwritten"))
assert not judged(b=whole(B, "shared"))
for flag in ("unknown_loc", "delalloc", "encoded", "not_aligned", "inline"):
    assert not judged(b=whole(B, flag)), flag
assert not judged(spaces=4)
print("d02_sb_q3: all cases as expected")
