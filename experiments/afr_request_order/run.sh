#!/bin/sh
# run.sh BUILD_DIR: builds order_inproc against BUILD_DIR/libsnc_core.a, then runs both, RUNS (3) times.
set -eu
H=$(cd "$(dirname "$0")" && pwd)
B=$(cd "$1" && pwd)
W=$(mktemp -d /tmp/snc-order-XXXXXX)
trap 'rm -rf "$W"' EXIT
c++ -std=c++20 -O2 -DNDEBUG -I"$H/../../include" -I"$H/../../tests" "$H/order_inproc.cpp" -o "$W/order_inproc" \
  "$B/libsnc_core.a" "$B/libsnc_tls.a" "${OPENSSL_ROOT_DIR:-/opt/openssl-3.5.10}/lib/libssl.a" \
  "${OPENSSL_ROOT_DIR:-/opt/openssl-3.5.10}/lib/libcrypto.a" -lmimalloc -lxxhash -luring -ldl -lpthread
for i in $(seq "${RUNS:-3}"); do
  echo "== run $i: order_tcp"
  python3 "$H/order_tcp.py" "$B"
  echo "== run $i: order_inproc"
  "$W/order_inproc" "$W" 2>&1 | grep -v "superblock placement PASS"
done
