#!/bin/bash
# TB-1 (docs/r640/TB1_RESTATE_PROBE_READ.md): both points in order, fail closed.
# OUT/status.txt gets a "rate R exit N" line for each point that ran, then
# COMPLETE, or INCOMPLETE and why, then "runner exit N". The first failed
# identity check, load, verification or drain stops the run; the script exits
# with the failed load's status, else 1. Logs are copied to OUT; SCRATCH must be
# empty or new and is never deleted. An earlier status.txt or scratch is refused
# (exit 2) and left untouched.
# Usage: tb1_run.sh OUT SCRATCH
# The TB1_* overrides are honoured only with TB1_TEST=1 (tests/test_tb1_runner.py).
set -u
OUT=$1 S=$2
[ -n "${TB1_TEST:-}" ] || unset TB1_POINTS TB1_SERVER_CPUS TB1_CLIENT_CPUS TB1_OBJECTS TB1_NOFILE TB1_LOAD TB1_IDENTITY
[ -e "$OUT/status.txt" ] && { echo "$OUT/status.txt exists: earlier evidence, not overwritten" >&2; exit 2; }
[ -z "$(ls -A "$S" 2>/dev/null)" ] || { echo "$S is not empty: earlier scratch, not reused" >&2; exit 2; }
mkdir -p "$OUT" "$S" || exit 1
trap 'echo "runner exit $?" >> "$OUT/status.txt"' EXIT
fail() { echo "INCOMPLETE: $1" >> "$OUT/status.txt"; exit "$2"; }
env | grep -q '^RESTATE_' && fail "RESTATE_* already set in the environment: $(env | grep -o '^RESTATE_[A-Z_]*' | tr '\n' ' ')" 1
ulimit -n "${TB1_NOFILE:-65536}" || fail "ulimit -n ${TB1_NOFILE:-65536} failed" 1
export RESTATE_DEFAULT_NUM_PARTITIONS=24 RESTATE_ROCKSDB_TOTAL_MEMORY_SIZE=2GiB
# Written to SCRATCH first: files in OUT would make the checkout dirty.
${TB1_IDENTITY:-python3 bench/identity.py restate bench/restate --config RS-01} > "$S/identity.json" 2> "$S/identity.err"
irc=$?
cp "$S/identity.json" "$S/identity.err" "$OUT/"
{ date -u; uname -r; git log --oneline -1; } > "$OUT/env.txt" 2>&1
[ "$irc" -eq 0 ] || fail "identity or effective configuration differs from RS-01 (identity.err)" 1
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
  echo "rate $R exit $rc" >> "$OUT/status.txt"
  cp "$S/r$R/server.log" "$OUT/server-$R.log" || nolog=1
  [ "$rc" -eq 0 ] || fail "load at rate $R exited $rc" "$rc"
  [ -z "${nolog:-}" ] || fail "rate $R: no server.log" 1
  grep -q '^verify: .*: ok$' "$OUT/load-$R.txt" || fail "conservation check at rate $R did not pass" 1
  grep -q '^  drained yes$' "$OUT/load-$R.txt" || fail "rate $R did not drain" 1
done
echo COMPLETE >> "$OUT/status.txt"
