#!/bin/sh
# Duet F3 probe: an extra empty stream directory in wal/, C++ vs Rust, at 2 shards.
set -u
B=/tmp/duet770b/build770; RS=$1; R=/tmp/duet770b/run; WP=17492
rm -f $R/w3.state
$B/snc_witness --port $WP --state $R/w3.state --new-state 1 > $R/w3.log 2>&1 &
WPID=$!
for i in $(seq 100); do ID=$($B/snc_ctl --control 127.0.0.1:$WP lease-authority 2>/dev/null) && break; sleep 0.1; done
start() { # bin dir -> prints exit/alive
  $1 --shards 2 --port 17700 --data-dir $2 --leases 127.0.0.1:$WP --lease-authority $ID > $2.log 2>&1 &
  P=$!; sleep 2
  if kill -0 $P 2>/dev/null; then kill -TERM $P; wait $P; echo "RAN (stopped, exit $?)"; else wait $P; echo "REFUSED exit $? : $(grep -v placement $2.log | tail -1)"; fi
}
for extra in s256 s1000 s255 s65536 s0002 s2; do
  for E in cxx rs; do
    if [ $E = cxx ]; then BIN=$B/snc_server; else BIN=$RS; fi
    D=$R/f3_${E}_$extra; rm -rf $D $D.log
    start $BIN $D >/dev/null
    ls $D/wal | tr '\n' ' ' >/dev/null
    mkdir $D/wal/$extra
    echo "$E +wal/$extra: $(start $BIN $D)"
  done
done
kill $WPID
