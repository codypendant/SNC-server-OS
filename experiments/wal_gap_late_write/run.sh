#!/bin/sh
# usage: run.sh BUILD_DIR [TRIALS]   (BUILD_DIR: a built tree with libsnc_core.a, libsnc_tls.a)
# Prints the kernel and filesystem, then runs every probe. Output: stdout (keep it as the raw record).
# Late writes are more frequent under disk load, e.g. in another shell:
#   while :; do dd if=/dev/zero of=/var/tmp/ddload bs=4M count=64 oflag=direct conv=fsync; done
set -e
B=$(cd "$1" && pwd); H=$(cd "$(dirname "$0")" && pwd); N=${2:-100}
O=$(mktemp -d /tmp/snc-wal-gap-XXXXXX); trap 'rm -rf "$O"' EXIT
uname -r; findmnt -T "$O" -o TARGET,FSTYPE,SOURCE,OPTIONS
cc -O2 -Wall "$H/late_write_after_reap.c" -o "$O/late" -luring
cc -O2 -Wall "$H/reuse_after_reap.c" -o "$O/reuse" -luring
c++ -O2 -std=c++20 -I"$H/../../include" -I"$H/../../src" "$H/late_wal_state.cpp" -o "$O/late_wal_state" \
  "$B/libsnc_core.a" "$B/libsnc_tls.a" $(grep -o '/[^ ]*libssl.a\|/[^ ]*libcrypto.a' "$B/CMakeCache.txt" | sort -ru) \
  -ldl -lmimalloc -lxxhash -luring
mkdir "$O/d"
for m in 0 1; do "$O/late" "$O/d" $m "$N"; done
for m in 6 2 1 3 4 0 5; do "$O/reuse" "$O/d" $m "$N"; done
"$O/late_wal_state"
