#!/bin/sh
# Usage: run.sh SRC BUILD  (SRC = checkout of PR #269 head c26470b0, BUILD = its cmake build dir with libsnc_core.a)
set -e
here=$(cd "$(dirname "$0")" && pwd)
c++ -O2 -g -DNDEBUG -std=c++20 -I"$1/include" -I"$1/tests" "$here/offline_promotion_l1f.cpp" -o "$2/offline_promotion_l1f" \
  "$2/libsnc_core.a" -lmimalloc -lxxhash -luring -lpthread
"$2/offline_promotion_l1f"
