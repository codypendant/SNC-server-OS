#!/bin/bash
# Duet: the Rust CI steps (rust.yml) and test_server_cli.py on both engines at one head. usage: suite.sh SRC TARGET OUT
S=$1; T=$2; O=$3; B=/tmp/duet807/build
export CARGO_TARGET_DIR=$T CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2
cd $S/rust
step() { echo "=== $1"; shift; "$@" > /tmp/duet807/step.log 2>&1; rc=$?; grep -E "^test result|FAILED|panicked|^error|failures:|test_server_cli|^c[0-9]+ |pass|fail" /tmp/duet807/step.log | grep -v "^test .* ok$" | tail -40; echo "rc=$rc"; }
{
step fmt cargo fmt --check
step clippy cargo clippy --all-targets --release -- -D warnings
step clippy-faults cargo clippy --all-targets --release --features faults -- -D warnings
step tests env SNC_REQUIRE_DIRECT=1 cargo test --release
step tests-faults cargo test --release --features faults --test placement --test init_crash --test server
cargo build --release -q
step cross_engine env SNC_CXX_XENGINE=$B/xengine cargo test --release --test cross_engine -- --ignored
step ring env SNC_CXX_RING=$B/ring_script cargo test --release --test ring -- --ignored
for seed in 1 2 3; do step differential-$seed env SNC_SEED=$seed SNC_CXX_SERVER=$B/snc_server cargo test --release --test differential -- --ignored; done
cd $S
step server_cli-cxx python3 tests/test_server_cli.py $B
step server_cli-rust python3 tests/run_on_engine.py $B $T/release/snc_rs_server test_server_cli.py
echo SUITEDONE
} > $O 2>&1
