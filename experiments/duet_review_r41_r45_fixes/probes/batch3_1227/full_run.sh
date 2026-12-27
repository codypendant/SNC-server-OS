#!/bin/bash
# Full run at a head: $1 = 747|749. Build, fmt, clippy (with and without faults), suite, faults tests, CI cross-engine steps, Duet probes.
N=$1; W=/tmp/duet747/w$N; export CARGO_TARGET_DIR=/tmp/duet747/t$N
cd $W/rust || exit 1
echo "head $(git rev-parse HEAD)"
cargo build -j2 --release --all-targets 2>&1 | tail -1
cargo fmt --check && echo FMT_OK
cargo clippy -j2 --all-targets --release -- -D warnings 2>&1 | tail -1
cargo clippy -j2 --all-targets --release --features faults -- -D warnings 2>&1 | tail -1
echo "== suite"; SNC_REQUIRE_DIRECT=1 cargo test -j2 --release 2>&1 | grep -E "^test result|Running tests|FAILED|panicked"
echo "== faults tests"; cargo test -j2 --release --features faults --test placement --test init_crash 2>&1 | grep -E "test result|FAILED"
/tmp/duet747/out/probes/ci_cross.sh $W $CARGO_TARGET_DIR 2>&1 | grep -E "^==|: fail|run_on_engine snc|test result|panicked|FAILED"
echo "== probes"; SNC_SHIM=/tmp/duet747/shim/slowio.so cargo test -j2 --release --test duet_probe -- --test-threads=1 --nocapture 2>&1 | grep -E "^p[0-9]|panicked|test result"
