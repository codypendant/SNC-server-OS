#!/usr/bin/env python3
"""R640 identity check (docs/r640/TB_IDENTITY.md). For each of the 36 tuning
configurations, bench/identity.py --config under the environment qualify.py
gives it, then identity.py compare against that configuration's GitHub VM
qualification record (bench/results/dc1-trackb/qualification/ID.json).
Writes OUT/ID.json, OUT/ID.vm.json and OUT/ID.compare.txt. OUT must be outside
the checkout, or the tree is dirty. Exits 1 if any check or comparison fails.

Usage (from the repository root): r640_identity.py OUT PGBIN
"""
import json
import os
import subprocess
import sys

OUT, PGBIN = sys.argv[1], sys.argv[2]
os.makedirs(OUT, exist_ok=True)
bad = []
for base, cs in json.load(open("bench/results/dc1-trackb/tuning.json")).items():
    for c in cs:
        ID = c["id"]
        env = {k: v for k, v in os.environ.items() if not k.startswith("RESTATE_") and k != "PG_SETTINGS"}
        if base == "restate":
            env.update({"RESTATE_" + k.upper().replace("-", "_"): str(v) for k, v in c["settings"].items()})
            argv = ["restate", "bench/restate"]
        else:
            env["PG_SETTINGS"] = json.dumps(c["settings"])
            argv = ["postgres", PGBIN]
        r = subprocess.run(["python3", "bench/identity.py", *argv, "--config", ID], env=env, capture_output=True,
                           text=True)
        open(f"{OUT}/{ID}.json", "w").write(r.stdout)
        open(f"{OUT}/{ID}.vm.json", "w").write(
            json.load(open(f"bench/results/dc1-trackb/qualification/{ID}.json"))["identity"])
        cmp = subprocess.run(["python3", "bench/identity.py", "compare", f"{OUT}/{ID}.vm.json", f"{OUT}/{ID}.json"],
                             capture_output=True, text=True)
        open(f"{OUT}/{ID}.compare.txt", "w").write(cmp.stdout + cmp.stderr)
        print(f"{ID}: identity {'ok' if r.returncode == 0 else 'MISMATCH ' + r.stderr.strip()}; "
              f"compare with the VM {'ok' if cmp.returncode == 0 else 'DIFF (' + ID + '.compare.txt)'}")
        if r.returncode or cmp.returncode:
            bad.append(ID)
print(f"R640 identity: {36 - len(bad)} of 36 ok" + (f"; failed: {' '.join(bad)}" if bad else ""))
sys.exit(1 if bad else 0)
