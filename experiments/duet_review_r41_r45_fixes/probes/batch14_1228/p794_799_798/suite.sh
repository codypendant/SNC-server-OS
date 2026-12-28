#!/bin/bash
# Duet #794 at 3f784625: the Rust job's steps (rust.yml) and test_server_cli on both engines, local.
cd /tmp/duet794b/wt/rust || exit 1
export CARGO_TARGET_DIR=/tmp/duet794b/target CARGO_BUILD_JOBS=2
B=/tmp/duet794b/build
s() { echo "== $1"; }
s "cargo test (SNC_REQUIRE_DIRECT=1)"; SNC_REQUIRE_DIRECT=1 cargo test --release -- --test-threads=2 2>&1 | grep -E "^test result|FAILED|panicked|^failures" | awk '{print}' | sort | uniq -c
s "faults"; cargo test --release --features faults --test placement --test init_crash --test server -- --test-threads=2 2>&1 | grep -E "^test result|FAILED|panicked"
s "cross_engine"; SNC_CXX_XENGINE=$B/xengine cargo test --release --test cross_engine -- --ignored 2>&1 | grep -E "^test result|FAILED|panicked"
s "ring"; SNC_CXX_RING=$B/ring_script cargo test --release --test ring -- --ignored 2>&1 | grep -E "^test result|FAILED|panicked"
for seed in 1 2 3; do s "differential $seed"; SNC_SEED=$seed SNC_CXX_SERVER=$B/snc_server cargo test --release --test differential -- --ignored 2>&1 | grep -E "^test result|FAILED|panicked"; done
s "run_on_engine (all listed Python tests on Rust)"; python3 ../tests/run_on_engine.py ../../build /tmp/duet794b/target/release/snc_rs_server 2>&1 | tail -15
s "test_server_cli on C++"; python3 ../tests/run_on_engine.py $B cxx test_server_cli.py 2>&1 | tail -5
echo SUITE-DONE
