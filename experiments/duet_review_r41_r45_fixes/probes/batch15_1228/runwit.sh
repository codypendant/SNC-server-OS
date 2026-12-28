#!/bin/sh
# usage: runwit.sh TARGETDIR SRC OUT seeds...
T=$1; S=$2; O=$3; shift 3
cd "$S/rust" || exit 1
for seed in "$@"; do
  echo "== seed $seed" 
  SNC_SEED=$seed SNC_CXX_WITNESS=/tmp/duet807/build/snc_witness TMPDIR=/dev/shm CARGO_TARGET_DIR=$T CARGO_BUILD_JOBS=2 \
    sh -c 'exec cargo test --release --test witness -- --ignored --test-threads=2' 2>&1 | grep -E "^test |test result|panicked|FAILED|failures" 
done > "$O" 2>&1
echo WITDONE >> "$O"
