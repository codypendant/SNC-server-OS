#!/bin/bash
# usage: suite.sh HEAD  (runs rust.yml's rust job steps that need no root, at /tmp/duet775c/wHEAD)
h=$1; W=/tmp/duet775c/w$h; export CARGO_TARGET_DIR=/tmp/duet775c/t$h CARGO_BUILD_JOBS=2 TMPDIR=/tmp/duet775c/tmp
cd $W/rust
step(){ echo "=== $*"; "$@" 2>&1 | grep -E "^test result|FAILED|panicked|^error|warning: |failures:|^    [a-z_:]+$|pass|fail|not yet" | grep -v "^test .* ok$" | tail -40; echo "=== rc=${PIPESTATUS[0]}"; }
step cargo fmt --check
step cargo clippy --all-targets --release -- -D warnings
step cargo clippy --all-targets --release --features faults -- -D warnings
step env SNC_REQUIRE_DIRECT=1 cargo test --release
grep -o "cargo test --release --features faults.*" $W/.github/workflows/rust.yml
eval "step $(grep -o 'cargo test --release --features faults.*' $W/.github/workflows/rust.yml)"
step cargo build --release
step python3 ../tests/run_on_engine.py /tmp/duet775c/build $CARGO_TARGET_DIR/release/snc_rs_server
step env SNC_CXX_XENGINE=/tmp/duet775c/build/xengine cargo test --release --test cross_engine -- --ignored
step env SNC_CXX_RING=/tmp/duet775c/build/ring_script cargo test --release --test ring -- --ignored
for seed in 1 2 3; do step env SNC_SEED=$seed SNC_CXX_SERVER=/tmp/duet775c/build/snc_server cargo test --release --test differential -- --ignored --nocapture; done
