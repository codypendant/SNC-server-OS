#!/bin/bash
cd /tmp/duet783/build
export OPENSSL35=/home/user/openssl-3.5.10/bin/openssl
for t in test_replication test_restart_yield test_promote_guard test_two_copy test_baseline_ha test_migrate test_cluster test_primary_lease test_lease_witness test_witness; do
  s=$(date +%s); timeout 1500 ctest -R "^${t}\$" --output-on-failure > /tmp/duet783/out/suite_$t.log 2>&1; rc=$?
  echo "$t rc=$rc $(( $(date +%s)-s ))s" >> /tmp/duet783/out/suite.txt
done
echo DONE >> /tmp/duet783/out/suite.txt
