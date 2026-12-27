#!/bin/bash
# Runs the CI cross-engine steps of .github/workflows/rust.yml for one worktree. $1=worktree $2=target dir
W=$1; T=$2; B=/tmp/duet747/cbuild
cd "$W/rust" || exit 1
export CARGO_TARGET_DIR=$T
echo "== run_on_engine"; python3 ../tests/run_on_engine.py $B $T/release/snc_rs_server 2>&1 | tail -40
echo "== cross_engine"; SNC_CXX_XENGINE=$B/xengine cargo test -j2 --release --test cross_engine -- --ignored 2>&1 | grep -E "test |test result"
for seed in 1 2 3; do echo "== differential seed $seed"; SNC_SEED=$seed SNC_CXX_SERVER=$B/snc_server cargo test -j2 --release --test differential -- --ignored 2>&1 | grep -E "^test |test result|panicked"; done
