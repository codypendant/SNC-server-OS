#!/bin/bash
set -u
cd "$(dirname "$0")/.."
OUT=${TRACKA_OUT:-/srv/tracka-s1}
mkdir -p "$OUT"
export TRACKA_RUNS=${TRACKA_RUNS:-/srv/tracka-runs} PATH=$HOME/.cargo/bin:$PATH
SM=$(awk -F, 'NR > 1 && $1 != "A09" && $1 != "A10" {print $1}' ../../docs/DIRECTION_COMPARISON_TRACK_A_MATRIX.csv | sort -u)
for arm in ${TRACKA_ARMS:-snc dbos restate temporal langgraph}; do
  pts=""
  [ "$arm" = snc ] && pts=$SM
  echo "$(date -u +%FT%TZ) start $arm"
  /opt/ar1/bin/python3 -m tracka.batch "$arm" "$OUT/$arm.jsonl" $pts > "$OUT/$arm.log" 2>&1
  echo "$(date -u +%FT%TZ) end $arm exit $?"
done
/opt/ar1/bin/python3 - "$OUT" <<'PY'
import collections, json, pathlib, sys
out = pathlib.Path(sys.argv[1])
summary = {}
for f in sorted(out.glob("*.jsonl")):
    last = {}
    for line in f.read_text().splitlines():
        r = json.loads(line)
        last[(r["point"], r["seed"])] = r["verdict"]
    summary[f.stem] = dict(collections.Counter(last.values()))
(out / "summary.json").write_text(json.dumps(summary, indent=1))
print("done", json.dumps(summary))
PY
