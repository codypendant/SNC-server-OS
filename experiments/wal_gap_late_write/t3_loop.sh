#!/bin/bash
# AFR-R-49 T3: repeat test_crash for two builds side by side, three loops each,
# under a dd O_DIRECT load in OUT. test_crash removes its data directory after a
# pass and keeps it after a failure; where it creates it is compiled in (the
# R640 card points it at the data disk).
# usage: t3_loop.sh MAIN_BUILD FIX_BUILD OUT MINUTES
set -u
if [ "${1:-}" = loop ]; then  # loop NAME BUILD OUT END
  N=$2 B=$3 O=$4 END=$5 n=0 fail=0 gap=0 locked=0
  while [ "$(date +%s)" -lt "$END" ]; do
    n=$((n+1))
    if ! "$B/test_crash" > "$O/$N.run.log" 2>&1; then
      fail=$((fail+1)); cp "$O/$N.run.log" "$O/$N.fail-$n.log"
      grep -q "WAL gap" "$O/$N.run.log" && gap=$((gap+1))
      grep -q "still locked" "$O/$N.run.log" && locked=$((locked+1))
    fi
  done
  echo "RESULT $N runs=$n failed=$fail wal_gap=$gap still_locked=$locked" | tee "$O/$N.result"
  exit 0
fi
M=$1 F=$2 O=$3 MIN=$4
mkdir -p "$O"
{ uname -r; findmnt -T "$O" -o TARGET,FSTYPE,SOURCE,OPTIONS; } | tee "$O/host.txt"
( while :; do dd if=/dev/zero of="$O/ddload" bs=4M count=64 oflag=direct conv=fsync 2>/dev/null; done ) &
DD=$!
END=$(( $(date +%s) + MIN * 60 ))
P=()
for i in 1 2 3; do
  "$0" loop "main-$i" "$M" "$O" "$END" & P+=($!)
  "$0" loop "fix-$i" "$F" "$O" "$END" & P+=($!)
done
wait "${P[@]}"
pkill -P "$DD" dd; kill "$DD"; wait "$DD" 2>/dev/null; rm -f "$O/ddload"
cat "$O"/*.result
