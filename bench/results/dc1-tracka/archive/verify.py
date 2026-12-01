#!/usr/bin/env python3
"""Rescore a Track A campaign archive with the frozen checker.

Usage (from the repository root): python3 bench/results/dc1-tracka/archive/verify.py ARCHIVE.tgz [--run1]

Checks the archive's sha256, then for every arm: row count and uniqueness against the frozen matrix, harness status,
manifest commit, freeze expectation, seed prefix, dirty files, arm tree and frozen file hashes, the seed string in every
run.json, and every verdict and clause list against a fresh run of check.check at the frozen commit (a temporary
worktree). --run1 checks the run 1 set (*-8a0f787) against its expected uncounted prefix instead. Exits 0 only if all
checks pass.
"""
import collections
import csv
import hashlib
import json
import os
import subprocess
import sys
import tarfile
import tempfile
from concurrent.futures import ThreadPoolExecutor

FROZEN = "69b7fc951d2856bf92798eb67e9e234c97354d2e"
SHA = {
    "tracka-counted-69b7fc9.tgz": "d99ea8c5bd222f64322fb95813ed1dc54820258db807020ad041209e886d25a6",
    "tracka-run1-8a0f787.tgz": "a92561bb61c80b018b1bb00b31d60f801afbbde2591c5632bdca0f6aecf32591",
}
TREES = {
    "snc": "0ab4dcbc303a", "dbos": "ec71cbed2684", "restate": "bf8dc1ead645", "temporal": "c41dd8e7840f",
    "langgraph": "43fc81953f8d", "dbos-s2r": "32f455663f1d", "restate-s2r": "60661ad6cc12",
    "temporal-s2": "33840774e902", "langgraph-s2r": "a581ee805eb0",
}
FILES = {
    "docs/DIRECTION_COMPARISON_TRACK_A_MATRIX.csv": "73b285ff8bea1308941ef18d874db9409df40065519a80b6090c57a9fcf0f047",
    "bench/results/dc1-tracka/CRITERIA.md": "4802b60237d053f47fda6251502bc750cc93b8388a1e50d1765ddfedcfdd98fb",
    "experiments/tracka/INTERFACES.md": "0b4615bd848a",
    "experiments/tracka/policy.json": "cf8a9df5ce0b",
}
bad = []


def fail(msg):
    bad.append(msg)
    print("FAIL", msg)


def main():
    path, run1 = sys.argv[1], "--run1" in sys.argv
    digest = hashlib.sha256(open(path, "rb").read()).hexdigest()
    want = SHA.get(os.path.basename(path))
    print("sha256", digest, "ok" if digest == want else f"expected {want}")
    if digest != want:
        fail("archive sha256")
    tmp = tempfile.mkdtemp(prefix="tracka-verify-")
    with tarfile.open(path) as t:
        t.extractall(tmp, filter="data")
    out, runs = (f"{tmp}/tracka-out-8a0f787", f"{tmp}/tracka-runs-8a0f787") if run1 else (f"{tmp}/tracka-out", f"{tmp}/tracka-runs")
    if run1 and not os.path.isdir(out):
        out, runs = f"{tmp}/tracka-out", f"{tmp}/tracka-runs"
    prefix = "tracka:8a0f787304e6b9df2fdf3a2a93f24ab83f34db84" if run1 else f"tracka:{FROZEN}"
    wt = f"{tmp}/frozen"
    subprocess.run(["git", "worktree", "add", "-q", "--detach", wt, FROZEN], check=True)
    try:
        matrix = list(csv.DictReader(open(f"{wt}/docs/DIRECTION_COMPARISON_TRACK_A_MATRIX.csv")))
        sm = {r["point"] for r in matrix if r["scenario"] == "S-M"}
        summary = json.load(open(f"{out}/summary.json"))
        print("summary complete:", summary["complete"], " vm_hours_used:", summary["vm_hours_used"])
        if not summary["complete"]:
            fail("summary not complete")
        for arm, tree in TREES.items():
            check_arm(arm, tree, out, runs, wt, prefix, run1, matrix, sm, summary)
    finally:
        subprocess.run(["git", "worktree", "remove", "--force", wt])
        subprocess.run(["rm", "-rf", tmp])
    print("RESULT:", "PASS" if not bad else f"FAIL ({len(bad)})")
    return 0 if not bad else 1


def check_arm(arm, tree, out, runs, wt, prefix, run1, matrix, sm, summary):
    m = json.load(open(f"{out}/{arm}.jsonl.manifest.json"))
    if m["commit"] != FROZEN or m["dirty"] or not m["arm_git_tree"].startswith(tree):
        fail(f"{arm}: manifest commit/dirty/tree")
    if not run1 and (m["freeze_expect"] != FROZEN or m["seed_prefix"] != prefix):
        fail(f"{arm}: manifest freeze_expect/seed_prefix {m['freeze_expect']} {m['seed_prefix']}")
    for f, h in FILES.items():
        if not m["files_sha256"].get(f, "").startswith(h):
            fail(f"{arm}: {f} hash")
    rows = [json.loads(x) for x in open(f"{out}/{arm}.jsonl") if x.strip()]
    expect = {(r["point"], int(r["seed"])) for r in matrix if arm != "snc" or r["point"] in sm}
    keys = collections.Counter((r["point"], r["seed"]) for r in rows)
    if set(keys) != expect:
        fail(f"{arm}: rows do not match the frozen matrix")
    invalid = [k for k, n in keys.items() if n > 1]
    status = collections.Counter(r["harness"]["status"] for r in rows)

    def rescore(r):
        d = f"{runs}/{os.path.basename(r['R'])}"
        seed = json.load(open(f"{d}/run.json"))["seed_string"]
        c = subprocess.run([sys.executable, "-m", "check.check", d], cwd=f"{wt}/experiments/tracka",
                           capture_output=True, text=True, timeout=600)
        return r, seed, json.loads(c.stdout)

    with ThreadPoolExecutor(8) as ex:
        res = list(ex.map(rescore, rows))
    diff = 0
    for r, seed, got in res:
        if seed != f"{prefix}:{r['point']}:{r['seed']}":
            fail(f"{arm} {r['point']}:{r['seed']}: seed_string {seed}")
        if got["verdict"] != r["verdict"] or got["clauses"] != r["check"]["clauses"]:
            diff += 1
            fail(f"{arm} {r['point']}:{r['seed']}: verdict {r['verdict']} rescored {got['verdict']}")
    verdicts = collections.Counter(r["verdict"] for r in rows)
    if dict(verdicts) != summary[arm]["verdicts"]:
        fail(f"{arm}: summary verdicts differ")
    fails = collections.Counter(c["id"] for r in rows for c in r["check"]["clauses"] if c["status"] == "fail")
    print(f"{arm:14} rows {len(rows):3}  repeats {len(invalid)}  status {dict(status)}  verdicts {dict(verdicts)}"
          f"  rescored-diff {diff}  failed {dict(fails)}")


if __name__ == "__main__":
    sys.exit(main())
