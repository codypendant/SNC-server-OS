#!/bin/sh
# Usage: run.sh SRC BUILD  (SRC = checkout of main, BUILD = its cmake build dir with libsnc_core.a); exits 1 if an expected outcome does not hold
set -e
here=$(cd "$(dirname "$0")" && pwd)
c++ -O2 -g -DNDEBUG -std=c++20 -I"$1/include" -I"$1/tests" "$here/standalone_role_loss.cpp" -o "$2/standalone_role_loss" \
  "$2/libsnc_core.a" -lmimalloc -lxxhash -luring -lpthread
"$2/standalone_role_loss"
