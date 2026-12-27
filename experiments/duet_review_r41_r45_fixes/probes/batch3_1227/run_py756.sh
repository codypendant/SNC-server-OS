#!/bin/sh
cd /tmp/duet746/w756
for t in paxos_ballots witness_hardening; do for b in build-one build-two build-rs; do echo $t $b; done; done > /tmp/duet746/out/py756/list
for t in lease_blocks lease_witness refound_state sync_readiness fail_closed two_copy health ready_order restart_yield promote_guard proven async_failover witness primary_lease; do for b in build-two build-rs; do echo $t $b; done; done >> /tmp/duet746/out/py756/list
xargs -P 2 -L 1 sh -c 'log=/tmp/duet746/out/py756/$0-$1.log; s=$(date +%s); OPENSSL35=/home/user/openssl-3.5.10/bin/openssl timeout 1500 python3 tests/test_$0.py $1 > $log 2>&1; rc=$?; echo "$0 $1: rc=$rc $(( $(date +%s) - s ))s"' < /tmp/duet746/out/py756/list > /tmp/duet746/out/py756/summary 2>&1
echo ALLDONE >> /tmp/duet746/out/py756/summary
