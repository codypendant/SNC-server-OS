#!/bin/sh
# Usage: run.sh SRC BUILD  (SRC = checkout, BUILD = its cmake build dir with libsnc_core.a, libsnc_tls.a)
set -e
here=$(cd "$(dirname "$0")" && pwd)
ssl=${OPENSSL_ROOT:-/opt/openssl-3.5.10}
c++ -O2 -g -DNDEBUG -std=c++20 -I"$1/include" -I"$1/tests" "$here/f1_own_role.cpp" -o "$2/f1_own_role" \
  "$2/libsnc_core.a" "$2/libsnc_tls.a" "$ssl/lib/libssl.a" "$ssl/lib/libcrypto.a" -ldl -lmimalloc -lxxhash -luring -lpthread
"$2/f1_own_role"
