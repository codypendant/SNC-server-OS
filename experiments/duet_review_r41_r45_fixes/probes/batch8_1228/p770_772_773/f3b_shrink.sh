#!/bin/sh
# Duet F3b probe: (a) empty wal/s002 added at 2 shards; (b) 4 shards then 2 shards with no records; C++ vs Rust.
set -u
B=/tmp/duet770b/build770; RS=$1; R=/tmp/duet770b/run; WP=17493
rm -f $R/w4.state
$B/snc_witness --port $WP --state $R/w4.state --new-state 1 > $R/w4.log 2>&1 &
WPID=$!
for i in $(seq 100); do ID=$($B/snc_ctl --control 127.0.0.1:$WP lease-authority 2>/dev/null) && break; sleep 0.1; done
start() { # bin dir shards
  $1 --shards $3 --port 17800 --data-dir $2 --leases 127.0.0.1:$WP --lease-authority $ID > $2.log 2>&1 &
  P=$!; sleep 2
  if kill -0 $P 2>/dev/null; then kill -TERM $P; wait $P; echo "RAN (exit $?) wal: $(ls $2/wal | tr '\n' ' ')"; else wait $P; echo "REFUSED exit $? : $(grep -v placement $2.log | tail -1)"; fi
}
for E in cxx rs; do
  if [ $E = cxx ]; then BIN=$B/snc_server; else BIN=$RS; fi
  D=$R/f3b_${E}_a; rm -rf $D $D.log; start $BIN $D 2 >/dev/null; mkdir $D/wal/s002
  echo "$E 2 shards + empty wal/s002: $(start $BIN $D 2)"
  D=$R/f3b_${E}_b; rm -rf $D $D.log; echo "$E start 4: $(start $BIN $D 4)"
  echo "$E then 2: $(start $BIN $D 2)"
  echo "$E then 3: $(start $BIN $D 3)"
done
kill $WPID
