#!/usr/bin/env python3
"""speed.py's verdict on runs whose outcome is known."""
import json
import os

import speed

HERE = os.path.dirname(os.path.abspath(__file__))
C = json.load(open(f"{HERE}/criteria.json"))
SPEED, P99 = {"kind": "speed"}, {"kind": "p99"}


def runs(cxx, rust, attempt=0, cell="x"):
    return [{"cell": cell, "engine": e, "attempt": attempt, "rep": i, "value": v}
            for e, vs in (("cxx", cxx), ("rust", rust)) for i, v in enumerate(vs)]


def said(cell, *a, **kw):
    return speed.verdict(C, cell, runs(*a, **kw))


FLAT = [100, 101, 99, 100, 100]
assert said(SPEED, FLAT, [x * 0.9 for x in FLAT])["verdict"] == "passed"
assert said(SPEED, FLAT, [x * 0.89 for x in FLAT])["verdict"] == "failed"
assert said(P99, FLAT, [x * 1.25 for x in FLAT])["verdict"] == "passed"
assert said(P99, FLAT, [x * 1.26 for x in FLAT])["verdict"] == "failed"
assert said(P99, FLAT, [x * 0.5 for x in FLAT])["verdict"] == "passed"

# Noisy on either side: once more, and then it stays undecided, good or bad.
NOISY = [100, 130, 80, 100, 100]
for a, b in ((NOISY, FLAT), (FLAT, NOISY)):
    v = said(SPEED, a, b)
    assert (v["verdict"], v["again"]) == ("not decided", True)
    v = speed.verdict(C, SPEED, runs(a, b) + runs(a, b, 1))
    assert (v["verdict"], v["again"]) == ("not decided", False)
assert speed.verdict(C, SPEED, runs(FLAT, NOISY) + runs(FLAT, [50] * 5, 1))["verdict"] == "failed"

# Too few, or one that does not count.
assert said(SPEED, FLAT, FLAT[:4])["verdict"] == "not decided"
assert said(SPEED, [], [])["verdict"] == "not decided"
v = runs(FLAT, FLAT)
v[7] = {**v[7], "void": "the log is not written directly"}
v = speed.verdict(C, SPEED, v)
assert v["verdict"] == "not decided" and "not written directly" in v["why"][0]

# A difference needs five per cent and ranges that do not meet; a wide one is to be explained.
assert said(SPEED, FLAT, [x * 0.94 for x in FLAT])["differ"]
assert not said(SPEED, FLAT, [x * 0.96 for x in FLAT])["differ"]
assert not said(SPEED, [96, 100, 100, 104, 108], [94, 94, 94, 95, 97])["differ"]
assert said(SPEED, FLAT, [x * 1.6 for x in FLAT])["explain"]

# The gate: every cell with a limit, and no other.
ALL = speed.cells(C)
names = [speed.name(x) for x in ALL]
assert len(names) == len(set(names)) == 36 + 18 + 4 + 2 + 18
good = [r for x in ALL for r in runs(FLAT, FLAT, cell=speed.name(x))]
good = [r for r in good if not r["cell"].startswith("tmpfs") or r["rep"] < C["reps_tmpfs"]]
assert speed.judge(C, good)[1] == "passed"
slow = [{**r, "value": r["value"] * (0.5 if r["engine"] == "rust" and r["cell"].startswith("tmpfs") else 1)} for r in good]
assert speed.judge(C, slow)[1] == "passed"
assert speed.judge(C, [r for r in good if r["cell"] != "move"])[1] == "not decided"
bad = [{**r, "value": 200} if r["cell"] == "memory all" and r["engine"] == "rust" else r for r in good]
assert speed.judge(C, [r for r in bad if r["cell"] != "move"])[1] == "failed"
print("test_speed: OK")
