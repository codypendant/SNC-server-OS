#!/bin/sh
# Usage: run.sh SRC BUILD
#   SRC   = checkout of main at fc2a6f42 (or later, to check fixes)
#   BUILD = its cmake build dir (snc_server, libsnc_core.a)
# Builds the three C++ reproducers against BUILD/libsnc_core.a, then runs every
# reproducer once. Each prints facts; read the output against README.md.
# Not part of the build or of ctest. Needs liburing, xxhash, mimalloc dev libs.
set -u
here=$(cd "$(dirname "$0")" && pwd)
src=$(cd "$1" && pwd)
build=$(cd "$2" && pwd)
export SNC_BUILD="$build"
libs="$build/libsnc_core.a -lmimalloc -lxxhash -luring -lpthread"
for p in idx_repro u16loop misdirected; do
  c++ -std=c++20 -O1 -I"$src/include" -I"$src/tests" "$here/$p.cpp" $libs -o "$build/review_$p" || exit 1
done

echo "== F1 session delete (exactly-once retry applies twice)"; python3 -I "$here/p_session_delete.py"
echo "== F2 slot-state delete (moved slot offline after restart)"; python3 -I "$here/p_slotstate_delete.py"
echo "== F3 unread answers grow memory (10 connections)"; python3 -I "$here/p_noread_mem.py" 10
echo "== F4 stray connects drop the replication link"; python3 -I "$here/p_repl_steal.py"
echo "== F5a half-close loses durable-write answers"; python3 -I "$here/p_halfclose.py"
echo "== F5b sequenced flag with short args"; python3 -I "$here/p_seq_short.py"
echo "== F6 misdirected --standby start demotes a primary"; "$build/review_misdirected"
echo "== F7 index shows undurable delete / key change"; "$build/review_idx_repro"; "$build/review_idx_repro" key
echo "== F8 history stream count 65536 hangs recovery (expect exit 124 for 65536)"
for n in 65535 65536; do timeout 20 "$build/review_u16loop" "$n" >/dev/null 2>&1; echo "  n=$n exit=$?"; done
