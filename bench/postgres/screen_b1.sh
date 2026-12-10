#!/bin/bash
# PostgreSQL B1 tuning screens (docs/r640/TB_SCREEN_PG.md), the B1 twin of
# screen_outbox.sh: PG-01..PG-12 of bench/results/dc1-trackb/tuning.json in
# order, one 30 s closed-loop run each at B1's 20% transfer point
# (--transfer 20 --reads 50, so reads, deposits and transfers all count)
# (rate far above capacity, so the 8 x 1,024 in-flight bound keeps every slot
# busy), throughput only (bench/screen_rate.py, from the ack log). Per configuration: identity.py --config, the load,
# and a 10 s blktrace sample taken by bench/blk_sample.sh (run as root) when
# SCRATCH/ID/blk.go appears. SCRATCH/report/status.txt gets one line per
# configuration; on exit SCRATCH/report is copied to OUT (files in the checkout
# during the run would make the next identity check dirty).
# A load that exits nonzero is recorded (screen none) and the screens go on;
# an identity mismatch, a missing server.log or sample, or, after a load that
# exited 0, no throughput or a sample with no flush or FUA request stops the
# run with INCOMPLETE. Only when all 12 ran does
# status.txt end with COMPLETE. SCRATCH must be empty or new; it is never
# deleted, and SCRATCH/stop is written on exit so the sampler ends too.
# PostgreSQL runs as this user (bench/durability/pg.py), from PGBIN.
# Usage: screen_b1.sh OUT SCRATCH PGBIN
# The SCREEN_* overrides are honoured only with SCREEN_TEST=1 (tests/test_screen_b1.py).
set -u
OUT=$1 S=$2 PGBIN=$3
[ -n "${SCREEN_TEST:-}" ] || unset SCREEN_IDS SCREEN_SERVER_CPUS SCREEN_CLIENT_CPUS SCREEN_OBJECTS SCREEN_NOFILE \
  SCREEN_LOAD SCREEN_IDENTITY SCREEN_BLK_DELAY SCREEN_BLK_WAIT
[ -e "$OUT/status.txt" ] && { echo "$OUT/status.txt exists: earlier evidence, not overwritten" >&2; exit 2; }
[ -z "$(ls -A "$S" 2>/dev/null)" ] || { echo "$S is not empty: earlier scratch, not reused" >&2; exit 2; }
R=$S/report
mkdir -p "$R" || exit 1
trap 'exit 143' TERM
trap 'rc=$?; touch "$S/stop"; echo "runner exit $rc" >> "$R/status.txt"; mkdir -p "$OUT" && cp "$R"/* "$OUT/"' EXIT
fail() { echo "INCOMPLETE: $1" >> "$R/status.txt"; exit 1; }
env | grep -q -E '^(PG_SETTINGS|PG_OUTBOX)=' && fail "PG_SETTINGS or PG_OUTBOX already set in the environment"
ulimit -n "${SCREEN_NOFILE:-65536}" || fail "ulimit -n ${SCREEN_NOFILE:-65536} failed"
{ date -u; uname -r; git log --oneline -1; } > "$R/env.txt" 2>&1
for ID in ${SCREEN_IDS:-PG-01 PG-02 PG-03 PG-04 PG-05 PG-06 PG-07 PG-08 PG-09 PG-10 PG-11 PG-12}; do
  cfg=$(python3 -c '
import json, sys
c, = [c for c in json.load(open("bench/results/dc1-trackb/tuning.json"))["postgres-b1"] if c["id"] == sys.argv[1]]
print(c["conns"], "PG_SETTINGS=" + json.dumps(c["settings"], separators=(",", ":")))
' "$ID") || fail "$ID not in tuning.json"
  read -r conns vars <<< "$cfg"
  D=$S/$ID
  mkdir -p "$D/mnt"
  env $vars ${SCREEN_IDENTITY:-python3 bench/identity.py postgres $PGBIN --config $ID} > "$D/identity.json" \
    2> "$D/identity.err"
  irc=$?
  cp "$D/identity.json" "$R/identity-$ID.json"; cp "$D/identity.err" "$R/identity-$ID.err"
  [ "$irc" -eq 0 ] || fail "$ID: identity or effective configuration differs (identity-$ID.err)"
  env $vars DLW_MNT="$D/mnt" taskset -c "${SCREEN_SERVER_CPUS:-2,4,6,8,10,12,14,16}" \
    python3 "${SCREEN_LOAD:-bench/durability/pg.py}" load "$PGBIN" build/resp_bench "$D/acks" \
    --cpus "${SCREEN_CLIENT_CPUS:-18,20,22,24,26,28,30,32}" --threads 8 --conns "$conns" --depth 1024 \
    --objects "${SCREEN_OBJECTS:-1000000}" --rate 1000000 --warmup 10 --seconds 30 --drain-s 10 --transfer 20 --reads 50 \
    --start-balance 1000000000000 > "$R/load-$ID.txt" 2>&1 &
  pid=$!
  sleep "${SCREEN_BLK_DELAY:-20}"; touch "$D/blk.go"
  wait $pid; rc=$?
  cp "$D/server.log" "$R/server-$ID.log" || fail "$ID: no server.log"
  for _ in $(seq "${SCREEN_BLK_WAIT:-60}"); do [ -e "$D/blk.done" ] && break; sleep 1; done
  cp "$D/blk.err" "$R/blk-$ID.err" 2>/dev/null
  cp "$D/blk.txt" "$R/blk-$ID.txt" 2>/dev/null || fail "$ID: no blktrace sample (is blk_sample.sh running as root?)"
  flush=$(awk '/^flush_or_fua /{print $2}' "$D/blk.txt")
  if [ "$rc" -ne 0 ]; then
    echo "$ID exit $rc screen none flush_or_fua ${flush:-0}" >> "$R/status.txt"
    continue
  fi
  [ "${flush:-0}" -gt 0 ] || fail "$ID: blktrace sample shows no flush or FUA request"
  python3 bench/screen_rate.py "$D/acks" 10 30 > "$R/rate-$ID.txt" 2>&1 || fail "$ID: no throughput from the ack log"
  echo "$ID exit $rc $(grep -o '^screen [0-9]* ops/s' "$R/rate-$ID.txt") flush_or_fua $flush" >> "$R/status.txt"
done
echo COMPLETE >> "$R/status.txt"
