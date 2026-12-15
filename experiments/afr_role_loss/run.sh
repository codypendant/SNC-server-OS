#!/bin/sh
# Usage: run.sh SRC BUILD [impl]  (SRC = checkout of main at f7a8d4c or later, BUILD = its cmake build dir with libsnc_core.a; impl = SRC has R-RL-2); exits 1 if an expected outcome does not hold
set -e
here=$(cd "$(dirname "$0")" && pwd)
c++ ${3:+-DRRL2_IMPL} -O2 -g -DNDEBUG -std=c++20 -I"$1/include" -I"$1/tests" "$here/offline_promotion_l1f.cpp" -o "$2/offline_promotion_l1f" \
  "$2/libsnc_core.a" -lmimalloc -lxxhash -luring -lpthread
"$2/offline_promotion_l1f"
