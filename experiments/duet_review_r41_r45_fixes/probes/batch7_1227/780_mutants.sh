#!/bin/bash
# Duet mutants for PR 780; each runs rust/tests/witness.rs (seed 1) against the C++ witness.
cd /tmp/duet772b/w780/rust
export CARGO_TARGET_DIR=/tmp/duet772b/t780 TMPDIR=/dev/shm/duet772b SNC_SEED=1 SNC_CXX_WITNESS=/tmp/duet772b/build/snc_witness
mut() {
  git checkout -q -- src
  python3 -I -c '
import sys; p,o,n=sys.argv[1:4]; s=open(p).read(); assert s.count(o)==1,(p,o); open(p,"w").write(s.replace(o,n))' "$2" "$3" "$4" || { echo "PATCH FAIL $1"; return; }
  echo "== $1"
  cargo test --release -j2 --test witness -- --ignored 2>&1 | grep -E "FAILED|panicked|^test result|error\[" | head -6
  cargo test --release -j2 --lib witness 2>&1 | grep -E "FAILED|^test result" | head -3
}
mut M1_no_20_digit_limit src/witness.rs 'if w.len() > 20 || !w' 'if !w'
mut M2_limit_21 src/witness.rs 'if w.len() > 20 ||' 'if w.len() > 21 ||'
mut M3_verb_cut_41 src/witness/trace.rs '.min(40)' '.min(41)'
git checkout -q -- src; git status --short; echo ALLDONE
