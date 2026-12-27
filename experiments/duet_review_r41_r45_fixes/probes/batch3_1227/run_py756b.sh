#!/bin/sh
cd /tmp/duet746/w756
for t in refound_state fail_closed two_copy health ready_order restart_yield promote_guard proven async_failover witness primary_lease; do for b in build-two build-rs; do echo $t $b; done; done > /tmp/duet746/out/py756/list2
xargs -P 2 -L 1 sh -c 'log=/tmp/duet746/out/py756/$0-$1.ns.log; s=$(date +%s); TMPDIR=/tmp/duet746/tmp OPENSSL35=/home/user/openssl-3.5.10/bin/openssl timeout 1800 /tmp/duet746/out/probes/ownnet.sh python3 tests/test_$0.py $1 > $log 2>&1; rc=$?; echo "$0 $1: rc=$rc $(( $(date +%s) - s ))s (own netns)"' < /tmp/duet746/out/py756/list2 >> /tmp/duet746/out/py756/summary 2>&1
for b in build-one build-two; do s=$(date +%s); TMPDIR=/tmp/duet746/tmp timeout 1800 /tmp/duet746/out/probes/ownnet.sh $b/test_cluster > /tmp/duet746/out/py756/test_cluster-$b.log 2>&1; echo "test_cluster $b: rc=$? $(( $(date +%s) - s ))s" >> /tmp/duet746/out/py756/summary; done
s=$(date +%s); TMPDIR=/tmp/duet746/tmp timeout 2400 /tmp/duet746/out/probes/ownnet.sh build-two/test_migrate > /tmp/duet746/out/py756/test_migrate-build-two.log 2>&1; echo "test_migrate build-two: rc=$? $(( $(date +%s) - s ))s" >> /tmp/duet746/out/py756/summary
echo ALLDONE >> /tmp/duet746/out/py756/summary
