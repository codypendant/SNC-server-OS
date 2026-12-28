#!/bin/bash
# Duet PR 814 mutants: apply one, build, run the tests that should catch it, revert.
M=/tmp/duet814/mut
export CARGO_TARGET_DIR=/tmp/duet814/target-mut
mkdir -p /tmp/duet814/rsbm
for f in /tmp/duet814/build/*; do n=$(basename "$f"); [ "$n" = snc_server ] || ln -sf "$f" /tmp/duet814/rsbm/"$n"; done
ln -sf /tmp/duet814/target-mut/release/snc_rs_server /tmp/duet814/rsbm/snc_server
W=$M/rust/src/bin/snc_rs_server/worker.rs; S=$M/rust/src/bin/snc_rs_server.rs
apply() {
  case $1 in
    M1) sed -i '299d' $W ;;
    M2) sed -i '299d' $W; sed -i '270s/if stopping == 0 { cfg.group_commit } else { Duration::ZERO }/cfg.group_commit/' $W ;;
    M3) sed -i '298s/ \&\& s.waiting.is_empty()//' $W ;;
    M4) sed -i '298s/stop.settled.load(Acquire) == s.shards/settled/' $W ;;
    M5) sed -i '54i\    if let Some(d) = dir { let _ = std::fs::create_dir_all(d); }' $S ;;
    M6) sed -i '136d' $S ;;
    M7) sed -i 's/(!did || stopping == STOP_TURNS)/(!did || false)/' $W ;;
  esac
}
for m in "$@"; do
  git -C $M checkout -q -- rust
  apply $m
  echo "=== $m: $(git -C $M diff --stat | tail -1)"
  (cd $M/rust && cargo build --release -j2 --bin snc_rs_server 2>&1 | grep -E "^error" | head -3)
  (cd $M/rust && for i in 1 2 3; do cargo test --release -j2 --test server it_stops 2>&1 | grep -E "^test result"; done)
  (cd /tmp/duet814 && timeout 600 python3 /tmp/duet814/wt/tests/test_server_cli.py /tmp/duet814/rsbm 2>&1 | grep -E "^c[0-9]+|Error|assert|ok$" | tail -3)
  (cd /tmp/duet814 && timeout 300 python3 /tmp/duet814/out/probes/stop_load.py /tmp/duet814/rsbm /tmp/duet814/target-mut/release/snc_rs_server 3 --gc 200000 --seed 11 2>&1 | grep "^run" | cut -c1-150)
  rm -rf /tmp/duet814/run-*
done
git -C $M checkout -q -- rust
