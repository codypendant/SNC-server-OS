import json
import os
import subprocess
import sys
import time
from pathlib import Path

from .run import HERE, REPO, matrix

PY = sys.executable
SM = sorted({r["point"] for r in matrix() if r["scenario"] == "S-M"})
SETS = {
    "s1": [("snc", SM), "dbos", "restate", "temporal", "langgraph"],
    "s2": ["dbos-s2r", "restate-s2r", "temporal-s2", "langgraph-s2r"],
}
PRIOR = REPO / "bench" / "results" / "dc1-tracka" / "VM_BUDGET.json"


def deadline(ledger):
    if not ledger.exists():
        ledger.write_text(json.dumps({"vm_started": time.time()}))
    led = json.loads(ledger.read_text())
    prior = json.loads(PRIOR.read_text())
    left_h = prior["cap_h"] - prior["spent_h"] - prior["margin_h"]
    return led["vm_started"] + left_h * 3600, led, prior


def expected(points):
    return {(r["point"], int(r["seed"])) for r in matrix() if r["point"] in points}


def verdicts(out):
    last = {}
    if out.exists():
        for line in out.read_text().splitlines():
            if line.strip():
                r = json.loads(line)
                last[(r["point"], r["seed"])] = r["verdict"]
    return last


def main():
    out, ledger = Path(sys.argv[1]), Path(sys.argv[2])
    sets = sys.argv[3:] or list(SETS)
    out.mkdir(parents=True, exist_ok=True)
    end, led, prior = deadline(ledger)
    env = {**os.environ, "TRACKA_DEADLINE": str(end)}
    summary, ok = {"deadline": end, "ledger": led, "prior": prior}, True
    for name in sets:
        for item in SETS[name]:
            arm, points = item if isinstance(item, tuple) else (item, [])
            f = out / f"{arm}.jsonl"
            print(time.strftime("%FT%TZ", time.gmtime()), "start", arm, flush=True)
            with open(out / f"{arm}.log", "a") as log:
                rc = subprocess.run(
                    [PY, "-m", "tracka.batch", arm, str(f), *points],
                    cwd=HERE,
                    env=env,
                    stdout=log,
                    stderr=log,
                ).returncode
            want = expected(points or {r["point"] for r in matrix()})
            got = verdicts(f)
            missing = sorted(want - got.keys())
            counts = {}
            for k in want:
                v = got.get(k, "unresolved")
                counts[v] = counts.get(v, 0) + 1
            complete = rc == 0 and not missing
            ok &= complete
            summary[arm] = {
                "set": name,
                "exit": rc,
                "complete": complete,
                "missing_as_unresolved": [list(m) for m in missing],
                "verdicts": counts,
            }
            print(time.strftime("%FT%TZ", time.gmtime()), "end", arm, rc, flush=True)
    summary["vm_hours_used"] = round(
        prior["spent_h"] + (time.time() - led["vm_started"]) / 3600, 2
    )
    summary["complete"] = ok
    (out / "summary.json").write_text(json.dumps(summary, indent=1))
    print("done" if ok else "INCOMPLETE", json.dumps(summary), flush=True)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
