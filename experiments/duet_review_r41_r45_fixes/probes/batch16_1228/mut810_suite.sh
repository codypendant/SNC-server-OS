#!/bin/bash
# Duet: do the Rust suite (default + differential seed 1) catch the surviving Rust value mutants?
W=/tmp/duet810/wt; K=rust/src/bin/snc_rs_server/worker.rs
export CARGO_TARGET_DIR=/tmp/duet810/target CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2
declare -A M
M[R3]='178s/mesh(n, RING, RING)/mesh(n, RING \/ 2, RING)/'
M[R4]='178s/mesh(n, RING, RING)/mesh(n, RING, 4 * RING)/'
M[R5]='195s/>= IDLE_SPIN)/>= IDLE_SPIN * 100)/'
for m in R3 R4 R5; do
  git -C $W checkout -q -- rust; sed -i "${M[$m]}" $W/$K; echo "=== $m"; git -C $W diff | grep '^[-+] '
  (cd $W/rust && SNC_REQUIRE_DIRECT=1 cargo test --release 2>&1 | awk '/test result/{split($0,a," ");p+=a[4];f+=a[6]} END{print "suite passed",p,"failed",f}')
  (cd $W/rust && SNC_SEED=1 SNC_CXX_SERVER=/tmp/duet810/build/snc_server cargo test --release --test differential -- --ignored 2>&1 | grep "test result")
done
git -C $W checkout -q -- rust; (cd $W/rust && cargo build --release -q --bin snc_rs_server); echo MUTDONE
