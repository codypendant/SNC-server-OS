#!/bin/bash
# AFR-R-49 T3: repeat test_crash for two builds side by side, three loops each,
# under a dd O_DIRECT load, every data directory on SCRATCH's filesystem (each
# loop gets its own /tmp, bind-mounted from SCRATCH in a private mount namespace).
# usage: sudo t3_loop.sh MAIN_BUILD FIX_BUILD SCRATCH MINUTES
set -u
[ "$(id -u)" -eq 0 ] || { echo "run with sudo" >&2; exit 2; }
if [ "${1:-}" = loop ]; then  # loop NAME BUILD SCRATCH END
  N=$2 B=$3 S=$4 END=$5 n=0 fail=0 gap=0 locked=0
  mkdir -p "$S/tmp-$N" && mount --bind "$S/tmp-$N" /tmp || exit 3
  while [ "$(date +%s)" -lt "$END" ]; do
    n=$((n+1))
    if ! "$B/test_crash" > "$S/out/$N.run.log" 2>&1; then
      fail=$((fail+1)); cp "$S/out/$N.run.log" "$S/out/$N.fail-$n.log"
      grep -q "WAL gap" "$S/out/$N.run.log" && gap=$((gap+1))
      grep -q "still locked" "$S/out/$N.run.log" && locked=$((locked+1))
    fi
    rm -rf /tmp/snc-crash-*
  done
  echo "RESULT $N runs=$n failed=$fail wal_gap=$gap still_locked=$locked" | tee "$S/out/$N.result"
  exit 0
fi
M=$1 F=$2 S=$3 MIN=$4
mkdir -p "$S/out"
{ uname -r; findmnt -T "$S" -o TARGET,FSTYPE,SOURCE,OPTIONS; } | tee "$S/out/host.txt"
( while :; do dd if=/dev/zero of="$S/ddload" bs=4M count=64 oflag=direct conv=fsync 2>/dev/null; done ) &
DD=$!
END=$(( $(date +%s) + MIN * 60 ))
P=()
for i in 1 2 3; do
  unshare -m --propagation private "$0" loop "main-$i" "$M" "$S" "$END" & P+=($!)
  unshare -m --propagation private "$0" loop "fix-$i" "$F" "$S" "$END" & P+=($!)
done
wait "${P[@]}"
kill "$DD"; wait "$DD" 2>/dev/null; rm -f "$S/ddload"
cat "$S/out/"*.result
