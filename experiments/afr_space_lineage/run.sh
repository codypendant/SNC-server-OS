#!/bin/sh
# Usage: run.sh SRC BUILD  (SRC = checkout of main, BUILD = its cmake build dir with libsnc_core.a); exits 1 if an expected outcome does not hold
set -e
here=$(cd "$(dirname "$0")" && pwd)
for t in standalone_role_loss cross_lineage_move pre_adoption_move; do
  c++ -O2 -g -DNDEBUG -std=c++20 -I"$1/include" -I"$1/tests" "$here/$t.cpp" -o "$2/$t" \
    "$2/libsnc_core.a" -lmimalloc -lxxhash -luring -lpthread
  "$2/$t"
done
