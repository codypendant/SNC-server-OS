#!/bin/bash
# Duet probe: syscalls each engine makes for a new nested --data-dir a/b/c. Usage: nest.sh BUILD RUST WORK
B=$1; R=$2; W=$3; cd "$W"
"$B/snc_witness" --port 7781 --new-state 1 --state "$W/w.state" >/dev/null 2>&1 & WP=$!
for i in $(seq 50); do ID=$("$B/snc_ctl" --control 127.0.0.1:7781 lease-authority 2>/dev/null) && break; sleep 0.1; done
for e in cxx rust; do
  bin=$B/snc_server; [ $e = rust ] && bin=$R
  strace -f -e trace=mkdir,mkdirat,fsync,openat -o "$W/$e.trace" "$bin" --shards 1 --port 0 --leases 127.0.0.1:7781 --lease-authority "$ID" --data-dir "$e/b/c" > /dev/null 2>&1 & P=$!
  sleep 3; kill -TERM $P; wait $P
  echo "== $e"; grep -E "mkdir|fsync" "$W/$e.trace" | grep -v ENOENT | head -12 | sed 's/^[0-9]* //'
done
kill $WP
