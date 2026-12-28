#!/bin/bash
# usage: run.sh LABEL TEST(new|old) T(t1|t3)  ; env SNC_MUT etc inherited
label=$1; which=$2; t=$3
if [ "$which" = new ]; then py=/tmp/duet800/wt/tests/test_health.py; else py=/tmp/duet800/oldtests/tests/test_health.py; fi
out=/tmp/duet800/out/probes/${label}_${which}_${t}.log
timeout 300 python3 $py /tmp/duet800/build $t > $out 2>&1; rc=$?
msg=$(grep -E "^AssertionError" $out | head -1 | cut -c1-80)
vals=$(grep -h "'max_stall_ms'" $out | sed -E "s/.*'(max_stall_ms[^,]*), '((after|last)_stall_ms[^,]*).*'status_s': ([0-9.]*).*'resumed': ([A-Za-z]*).*'acked_batches': ([0-9]*).*'missing': ([0-9]*).*/\1 \2 status_s=\4 resumed=\5 acked=\6 missing=\7/")
echo "$label $which $t rc=$rc | $vals | $msg"
