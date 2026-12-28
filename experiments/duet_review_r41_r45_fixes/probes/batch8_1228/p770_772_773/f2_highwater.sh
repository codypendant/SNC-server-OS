#!/bin/sh
# Duet F2 probe: superblock lease high-water after a start (and a restart) at N shards, C++ vs Rust.
set -u
B=/tmp/duet770b/build770; RS=$1; R=/tmp/duet770b/run; WP=17491
mkdir -p $R; rm -f $R/w.state
$B/snc_witness --port $WP --state $R/w.state --new-state 1 > $R/w.log 2>&1 &
WPID=$!
for i in $(seq 100); do ID=$($B/snc_ctl --control 127.0.0.1:$WP lease-authority 2>/dev/null) && break; sleep 0.1; done
echo "authority $ID"
run() { # engine dir shards port
  $1 --shards $3 --port $4 --data-dir $2 --leases 127.0.0.1:$WP --lease-authority $ID > $2.log 2>&1 &
  P=$!; sleep 2; kill -TERM $P; wait $P; echo "  exit $?"
}
for N in 1 2 3 4; do
  for E in cxx rs; do
    if [ $E = cxx ]; then BIN=$B/snc_server; else BIN=$RS; fi
    D=$R/hw_${E}_$N; rm -rf $D $D.log
    run $BIN $D $N 17600
    echo "$E N=$N first:   $($B/snc_ctl high-water $D 2>&1 | tr '\n' ' ')"
    run $BIN $D $N 17600
    echo "$E N=$N restart: $($B/snc_ctl high-water $D 2>&1 | tr '\n' ' ')"
  done
done
kill $WPID
