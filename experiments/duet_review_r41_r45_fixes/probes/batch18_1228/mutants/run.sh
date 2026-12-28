#!/bin/bash
# Each mutant: restore rust/ in the review worktree, apply, build, run the claimed test. Results in results.txt.
W=/tmp/duet820/wt
for m in A_refused_logged B_refused_kept_unlogged C_respond_gone_panics D_fixed_uuid E1_all_first_cpu E2_pin_by_index E3_no_pin F_lease_1s; do
  git -C $W checkout -q -- rust
  python3 /tmp/duet820/out/probes/mutants/mut.py $W/rust $m || { echo "$m NOT-APPLIED" >> results.txt; continue; }
  (cd $W/rust && CARGO_TARGET_DIR=/tmp/duet820/target cargo build -q --release -j2 --bin snc_rs_server) > build_$m.log 2>&1 || { echo "$m BUILD-FAIL" >> results.txt; continue; }
  timeout 300 python3 /tmp/duet820/out/probes/c14only.py /tmp/duet820/rsbuild $W/tests > c14_$m.log 2>&1
  echo "$m c14 exit=$? $(grep -E 'C14 (PASS|FAIL)' c14_$m.log | head -c 300)" >> results.txt
done
for m in G_no_twice_assert H_lease_end_55 F_lease_1s; do
  git -C $W checkout -q -- rust
  python3 /tmp/duet820/out/probes/mutants/mut.py $W/rust $m
  (cd $W/rust && CARGO_TARGET_DIR=/tmp/duet820/target cargo test -q --release -j2 --lib an_id_given_out_twice; echo "lib exit=$?"; CARGO_TARGET_DIR=/tmp/duet820/target cargo test -q --release -j2 --test numbers; echo "numbers exit=$?") > ut_$m.log 2>&1
  echo "$m unit: $(grep -E 'exit=|test result' ut_$m.log | tr '\n' ' ')" >> results.txt
done
git -C $W checkout -q -- rust
(cd $W/rust && CARGO_TARGET_DIR=/tmp/duet820/target cargo build -q --release -j2 --bin snc_rs_server)
echo DONE >> results.txt
