#!/bin/bash
# TB-1 (docs/r640/TB1_RESTATE_PROBE_READ.md): both points in order, fail closed.
# OUT/status.txt gets a "rate R exit N" line for each point that ran, then
# COMPLETE, or INCOMPLETE and why. The first failed identity check, load,
# verification or drain stops the run; the script exits with the failed
# load's status, else 1. Logs are copied to OUT; SCRATCH is never deleted.
# Usage: tb1_run.sh OUT SCRATCH
# (TB1_POINTS, TB1_SERVER_CPUS, TB1_CLIENT_CPUS, TB1_OBJECTS, TB1_NOFILE, TB1_LOAD and
# TB1_IDENTITY exist for tests/test_tb1_runner.py.)
set -u
OUT=$1 S=$2
fail() { echo "INCOMPLETE: $1" >> "$OUT/status.txt"; exit "$2"; }
[ -e "$OUT/status.txt" ] && { echo "$OUT/status.txt exists: earlier evidence, not overwritten" >&2; exit 2; }
mkdir -p "$OUT" "$S"
ulimit -n "${TB1_NOFILE:-65536}" || fail "ulimit -n ${TB1_NOFILE:-65536} failed" 1
export RESTATE_DEFAULT_NUM_PARTITIONS=24 RESTATE_ROCKSDB_TOTAL_MEMORY_SIZE=2GiB
${TB1_IDENTITY:-python3 bench/identity.py restate bench/restate --config RS-01} > "$OUT/identity.json" 2> "$OUT/identity.err" \
  || fail "identity or effective configuration differs from RS-01 (identity.err)" 1
for P in ${TB1_POINTS:-2500:600 5000:300}; do
  R=${P%:*} T=${P#*:}
  export DLW_MNT=$S/r$R/mnt
  mkdir -p "$DLW_MNT"
  taskset -c "${TB1_SERVER_CPUS:-2,4,6,8,10,12,14,16}" python3 "${TB1_LOAD:-bench/durability/restate.py}" load \
    bench/restate build/resp_bench "$S/r$R/acks" --cpus "${TB1_CLIENT_CPUS:-18,20,22,24,26,28,30,32}" --threads 8 \
    --conns 64 --depth 1024 --objects "${TB1_OBJECTS:-1000000}" --rate "$R" --warmup 10 --seconds "$T" --drain-s 10 \
    --transfer 100 --start-balance 1000000000000 --verify --probe-pct 0.2 --probe-slo-us 10000 --probe-grace-us 1000 \
    --probe-accounts 1024 > "$OUT/load-$R.txt" 2>&1
  rc=$?
  cp "$S/r$R/server.log" "$OUT/server-$R.log" 2>/dev/null || echo "rate $R: no server.log" >> "$OUT/status.txt"
  echo "rate $R exit $rc" >> "$OUT/status.txt"
  [ "$rc" -eq 0 ] || fail "load at rate $R exited $rc" "$rc"
  grep -q '^verify: .*: ok$' "$OUT/load-$R.txt" || fail "conservation check at rate $R did not pass" 1
  grep -q '^  drained yes$' "$OUT/load-$R.txt" || fail "rate $R did not drain" 1
done
echo COMPLETE >> "$OUT/status.txt"
