#!/usr/bin/env python3
"""Duet #798: Duet verdicts in the queue at a99bf7df that main's queue does not have, each against Duet's review file
at that head and the commit named."""
import re, subprocess, sys
def tuples(path):
    out = set()
    for line in open(path).read().splitlines():
        m = re.match(r"\| #(\d+) ", line)
        if not m: continue
        for v in re.finditer(r"\*\*Duet ([A-Za-z ()]+?)\*\*([^`]{0,60})`([0-9a-f]{7})`([^(]{0,60})\(`([0-9a-f]{7})`", line):
            out.add((m.group(1), v.group(1), v.group(3), v.group(5)))
        for v in re.finditer(r"Duet confirms[^`]{0,80}`([0-9a-f]{7})`[^(]{0,20}\(`([0-9a-f]{7})`", line):
            out.add((m.group(1), "CONFIRMS", v.group(1), v.group(2)))
    return out
new = tuples(sys.argv[1]) - tuples(sys.argv[2])
B = "investigations/duet/review-r41-r45-fixes"
G = ["git", "-C", "/home/claude/snc-server-os"]
files = subprocess.run(G + ["ls-tree", "-r", "--name-only", B, "experiments/duet_review_r41_r45_fixes/"], capture_output=True, text=True).stdout.split()
for pr, verdict, head, commit in sorted(new):
    cands = [f for f in files if re.search(rf"REVIEW_PR{pr}_{head}", f)]
    full = subprocess.run(G + ["rev-parse", "--verify", "-q", commit + "^{commit}"], capture_output=True, text=True).stdout.strip()
    on_branch = subprocess.run(G + ["merge-base", "--is-ancestor", full or "x", B]).returncode == 0
    said = []
    for f in cands:
        txt = subprocess.run(G + ["show", f"{commit}:{f}"], capture_output=True, text=True).stdout
        m = re.search(r"Verdict:\s*\**([A-Z]+)[^\n]*", txt)
        said.append((f.split("/")[-1], "in commit" if txt else "NOT in that commit", m.group(0)[:90] if m else None))
    print(pr, verdict, head, commit, "commit on branch" if on_branch else "COMMIT NOT ON BRANCH", said)
