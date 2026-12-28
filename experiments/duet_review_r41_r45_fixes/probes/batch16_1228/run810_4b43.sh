#!/bin/bash
# Duet: PR 810 at 4b43e0c3 (head moved during review). Baselines, then mutants (pattern seds), then Rust CI suite.
W=/tmp/duet810/wt; B=/tmp/duet810/build; O=/tmp/duet810/out/probes/h4b43
mkdir -p $O
export CARGO_TARGET_DIR=/tmp/duet810/target CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2
RS=$CARGO_TARGET_DIR/release/snc_rs_server
rs_cli(){ (cd $W && timeout 900 python3 tests/run_on_engine.py $B $RS test_server_cli.py > $O/$1.log 2>&1; echo "rs cli rc=$?"; grep -E "Error|^ *assert" $O/$1.log | head -3); }
cx_cli(){ (cd $W && timeout 900 python3 tests/test_server_cli.py $B > $O/$1.log 2>&1; echo "cxx cli rc=$?"; grep -E "Error|^ *assert" $O/$1.log | head -3); }
(cd $W/rust && cargo build --release -q --bin snc_rs_server && cargo test --release -q --test numbers 2>&1 | grep "test result")
echo "=== baseline"; cx_cli base_cxx; rs_cli base_rs
A=rust/src/bin/snc_rs_server/admin.rs; K=rust/src/bin/snc_rs_server/worker.rs
declare -A F M E
add(){ F[$1]=$2; M[$1]=$3; E[$1]=$4; }
add R1_nodelay_dropped rust/src/conn.rs '/let _ = s.set_nodelay(true);/d' rs
add R8_nodelay_then_off rust/src/conn.rs 's/let _ = s.set_nodelay(true);/let _ = s.set_nodelay(true); let _ = s.set_nodelay(false);/' rs
add R5_idle_spin_x100 $K 's/>= IDLE_SPIN)/>= IDLE_SPIN * 100)/' rs
add R6c_both_wal_checks rust/src/node.rs 's/Ok(m) if !m.is_dir() => Err(not_a("directory", d, m.file_type())),/Ok(m) if !m.is_dir() => Ok(Vec::new()),/' rs
add A1_half_off_by_one $A 's/all.len() >= self.max/all.len() > self.max/' rs
add A2_evict_newest $A 's/all.pop_front()/all.pop_back()/' rs
add A3_queue_off_by_one $A 's/before > QUEUE_MAX/before >= QUEUE_MAX/' rs
add C1_nodelay_dropped src/net/conn_set.cpp '104d' cxx
add C4_idle_spin_x100 src/native/runtime.cpp '455s/\* 1000)/* 100000)/' cxx
for m in R1_nodelay_dropped R8_nodelay_then_off R5_idle_spin_x100 R6c_both_wal_checks A1_half_off_by_one A2_evict_newest A3_queue_off_by_one C1_nodelay_dropped C4_idle_spin_x100; do
  git -C $W checkout -q -- rust src
  sed -i "${M[$m]}" $W/${F[$m]}
  [ $m = R6c_both_wal_checks ] && sed -i 's/real(&dir.join("wal"))?;/if !dir.join("wal").is_dir() { return Ok(Vec::new()); }/' $W/rust/src/wal.rs
  echo "=== $m"; git -C $W diff | grep '^[-+] '
  if [ ${E[$m]} = rs ]; then
    (cd $W/rust && cargo build --release -q --bin snc_rs_server 2>&1 | grep -E "^error" | head -3); rs_cli $m
  else
    cmake --build $B -j2 --target snc_server 2>&1 | grep -E " error" | head -3; cx_cli $m
  fi
  pkill -u root -f "^/tmp/duet810/(build/snc_server|target/release/snc_rs_server)" && echo "(killed leftover server)"
done
git -C $W checkout -q -- rust src
cmake --build $B -j2 --target snc_server 2>&1 | grep " error"; (cd $W/rust && cargo build --release -q --bin snc_rs_server)
echo "=== rust CI suite at head"
cd $W/rust
SNC_REQUIRE_DIRECT=1 cargo test --release > $O/suite.log 2>&1; echo "suite rc=$?"; awk '/test result/{split($0,a," ");p+=a[4];f+=a[6];i+=a[8]} END{print "passed",p,"failed",f,"ignored",i}' $O/suite.log
cargo test --release --features faults --test placement --test init_crash --test server > $O/faults.log 2>&1; echo "faults rc=$?"; awk '/test result/{split($0,a," ");p+=a[4];f+=a[6]} END{print "passed",p,"failed",f}' $O/faults.log
SNC_CXX_XENGINE=$B/xengine cargo test --release --test cross_engine -- --ignored > $O/xengine.log 2>&1; echo "xengine rc=$?"; grep "test result" $O/xengine.log
SNC_CXX_RING=$B/ring_script cargo test --release --test ring -- --ignored > $O/ring.log 2>&1; echo "ring rc=$?"; grep "test result" $O/ring.log
for s in 1 2 3; do SNC_SEED=$s SNC_CXX_SERVER=$B/snc_server cargo test --release --test differential -- --ignored > $O/diff$s.log 2>&1; echo "diff seed $s rc=$?"; grep "test result" $O/diff$s.log; done
git -C $W status --short | head; echo ALLDONE
