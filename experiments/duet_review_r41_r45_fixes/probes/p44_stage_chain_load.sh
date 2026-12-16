#!/bin/bash
# usage: run.sh BIN N LABEL ; runs under CPU+disk load
BIN=$1; N=$2; L=$3
for i in 1 2 3 4; do ( while :; do :; done ) & done
( while :; do dd if=/dev/zero of=/tmp/load.$$ bs=1M count=200 oflag=direct status=none 2>/dev/null; rm -f /tmp/load.$$; done ) &
pass=0; fail=0
for i in $(seq 1 $N); do
  rm -rf /tmp/snc-chain-*; if timeout 300 $BIN > r323/$L.$i.log 2>&1; then pass=$((pass+1)); else fail=$((fail+1)); echo "$L run $i FAIL: $(grep -m1 -E 'CHECK|FAIL|Assert' r323/$L.$i.log)"; fi
done
kill $(jobs -p) 2>/dev/null; wait 2>/dev/null; rm -f /tmp/load.*
echo "$L: $pass pass, $fail fail of $N (load: 4 spin + dd direct)"
