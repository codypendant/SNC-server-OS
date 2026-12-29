#!/bin/sh
# Rust (faults build, SNC_FAULT=point:N:kill) and C++ in turn under load; acks checked after every start.
for f in dir-sync:1:kill dir-sync:2:kill rename:1:kill rename:2:kill reclaim:1:kill reclaim:2:kill reclaim:3:kill spare-sync:1:kill spare-sync:3:kill set-len:3:kill; do
  w=/tmp/duet840/run/f-$f; rm -rf $w; mkdir -p $w
  RS_FAULT=$f timeout 900 python3 -I /tmp/duet840/out/probes/killmix.py /tmp/duet840/wt /tmp/duet840/build /tmp/duet840/ftarget/release/snc_rs_server $w 8 11 altc > $w.out 2>&1
  echo "$f $(tail -n 1 $w.out)"
done
