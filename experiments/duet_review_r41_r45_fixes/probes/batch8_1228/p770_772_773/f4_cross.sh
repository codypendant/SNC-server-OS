#!/bin/sh
# Duet F4 probe: a directory Rust left after 4 -> 2 shards (no records), then opened by C++ at 2.
set -u
B=/tmp/duet770b/build770; RS=$1; R=/tmp/duet770b/run; WP=17494
rm -f $R/w5.state
$B/snc_witness --port $WP --state $R/w5.state --new-state 1 > $R/w5.log 2>&1 &
WPID=$!
for i in $(seq 100); do ID=$($B/snc_ctl --control 127.0.0.1:$WP lease-authority 2>/dev/null) && break; sleep 0.1; done
start() { # bin dir shards
  $1 --shards $3 --port 17900 --data-dir $2 --leases 127.0.0.1:$WP --lease-authority $ID > $2.log 2>&1 &
  P=$!; sleep 2
  if kill -0 $P 2>/dev/null; then kill -TERM $P; wait $P; echo "RAN (exit $?) wal: $(ls $2/wal | tr '\n' ' ')"; else wait $P; echo "REFUSED exit $? : $(grep -v placement $2.log | tail -1)"; fi
}
D=$R/f4_a; rm -rf $D $D.log
echo "rs 4: $(start $RS $D 4)"; echo "rs 2: $(start $RS $D 2)"; echo "cxx 2: $(start $B/snc_server $D 2)"
D=$R/f4_b; rm -rf $D $D.log
echo "rs 4: $(start $RS $D 4)"; echo "cxx 2: $(start $B/snc_server $D 2)"
D=$R/f4_c; rm -rf $D $D.log
echo "rs 2: $(start $RS $D 2)"; mkdir $D/wal/s002; echo "+s002 cxx 2: $(start $B/snc_server $D 2)"
kill $WPID
