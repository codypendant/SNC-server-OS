#!/bin/bash
cd /tmp/duet774/w777/rust && export CARGO_TARGET_DIR=/tmp/duet774/target
cargo test --release -j2 -q -- --test-threads=2 || exit 1
SNC_SEED=1 SNC_CXX_SERVER=/tmp/duet774/build/snc_server cargo test --release -j2 -q --test differential -- --ignored || exit 1
