#!/bin/sh
# Duet note probe: 2 shards, a record only on shard 0, then wal/s001 removed; C++ vs Rust. Uses net_bench-free python client.
set -u
B=/tmp/duet770b/build770; RS=$1; R=/tmp/duet770b/run; WP=17495
rm -f $R/w6.state
$B/snc_witness --port $WP --state $R/w6.state --new-state 1 > $R/w6.log 2>&1 &
WPID=$!
for i in $(seq 100); do ID=$($B/snc_ctl --control 127.0.0.1:$WP lease-authority 2>/dev/null) && break; sleep 0.1; done
for E in cxx rs; do
  if [ $E = cxx ]; then BIN=$B/snc_server; else BIN=$RS; fi
  D=$R/nr_$E; rm -rf $D
  $BIN --shards 2 --port 17950 --data-dir $D --leases 127.0.0.1:$WP --lease-authority $ID > $D.log 2>&1 &
  P=$!; sleep 2
  python3 -I /tmp/duet770b/out/probes/create_one.py 17950 || echo create-failed
  kill -TERM $P; wait $P
  rm -rf $D/wal/s001
  $BIN --shards 2 --port 17950 --data-dir $D --leases 127.0.0.1:$WP --lease-authority $ID > $D.log2 2>&1 &
  P=$!; sleep 2
  if kill -0 $P 2>/dev/null; then kill -TERM $P; wait $P; echo "$E: RAN without s001 (exit $?) wal: $(ls $D/wal|tr '\n' ' ')"; else wait $P; echo "$E: REFUSED exit $? : $(grep -v placement $D.log2 | tail -1)"; fi
done
kill $WPID
