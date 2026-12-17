#!/bin/sh
# usage: run.sh BUILD_DIR   (a built tree: libsnc_core.a, libsnc_tls.a)
# Late-write experiments want disk load: run e.g.
#   while :; do dd if=/dev/zero of=/tmp/snc-ddload bs=4M count=64 oflag=direct conv=fsync; done &
set -e
B=$(cd "$1" && pwd); H=$(cd "$(dirname "$0")" && pwd); O=$(mktemp -d /tmp/snc-wal-gap-XXXXXX)
cc -O2 "$H/late_write_after_reap.c" -o "$O/late" -luring
cc -O2 "$H/late_write_after_reap_written_extents.c" -o "$O/late_written" -luring
c++ -O2 -std=c++20 -I"$H/../../include" -I"$H/../../src" "$H/late_wal_state.cpp" -o "$O/late_wal_state" \
  "$B/libsnc_core.a" "$B/libsnc_tls.a" $(grep -o '/[^ ]*libssl.a\|/[^ ]*libcrypto.a' "$B/CMakeCache.txt" | sort -ru) \
  -ldl -lmimalloc -lxxhash -luring
cd "$O"   # the C experiments use /tmp/snc-late/f.bin
mkdir -p /tmp/snc-late
"$O/late" 100; "$O/late_written" 100; "$O/late_wal_state"
rm -rf "$O" /tmp/snc-late
