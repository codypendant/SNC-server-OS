#!/bin/bash
# Duet: PR 810 mutants at e027a936. Rust: numbers.rs + test_server_cli.py on snc_rs_server.
# C++: numbers.rs (reads C++ source) + test_server_cli.py on snc_server. Worktree /tmp/duet810/wt.
W=/tmp/duet810/wt; B=/tmp/duet810/build
export CARGO_TARGET_DIR=/tmp/duet810/target CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2
A=rust/src/bin/snc_rs_server/admin.rs; K=rust/src/bin/snc_rs_server/worker.rs
declare -A F M E
add(){ F[$1]=$2; M[$1]=$3; E[$1]=$4; }
add R1_nodelay_dropped rust/src/conn.rs '249d' rs
add R2_ring_512_text $K 's/RING: usize = 1024;/RING: usize = 512;/' rs
add R3_ring_slots_half_at_call $K '178s/mesh(n, RING, RING)/mesh(n, RING \/ 2, RING)/' rs
add R4_overflow_x4_at_call $K '178s/mesh(n, RING, RING)/mesh(n, RING, 4 * RING)/' rs
add R5_idle_spin_x100 $K '195s/>= IDLE_SPIN)/>= IDLE_SPIN * 100)/' rs
add R6_wal_file_treated_empty rust/src/wal.rs '227s/real(&dir.join("wal"))?;/if !dir.join("wal").is_dir() { return Ok(Vec::new()); }/' rs
add R7_type_id_plus1 rust/src/account.rs '47s/type_id: TYPE_ID,/type_id: TYPE_ID + 1,/' rs
add A1_half_off_by_one $A '49s/all.len() >= self.max/all.len() > self.max/' rs
add A2_evict_newest $A '57s/all.pop_front()/all.pop_back()/' rs
add A3_queue_off_by_one $A '401s/before > QUEUE_MAX/before >= QUEUE_MAX/' rs
add C1_nodelay_dropped src/net/conn_set.cpp '104d' cxx
add C2_ring_slots_half_at_use src/native/runtime.cpp '531s/new Ring(cfg.ring_slots)/new Ring(cfg.ring_slots \/ 2)/' cxx
add C3_overflow_x4_at_use src/native/runtime.cpp '135s/>= tl_rt->cfg.overflow_limit/>= 4 * tl_rt->cfg.overflow_limit/;176s/>= tl_rt->cfg.overflow_limit/>= 4 * tl_rt->cfg.overflow_limit/' cxx
add C4_idle_spin_x100 src/native/runtime.cpp '455s/\* 1000)/* 100000)/' cxx
add C5_wal_file_treated_missing src/core/storage.cpp "241s/storage_fatal(\"not a directory: \" + dir);/return;/" cxx
add C6_ring_1024_text_overridden tools/snc_server.cpp '475a\  cfg.runtime.ring_slots = 512;' cxx
add R6b_node_wal_file_empty rust/src/node.rs '46s/Ok(m) if !m.is_dir() => Err(not_a("directory", d, m.file_type())),/Ok(m) if !m.is_dir() => Ok(Vec::new()),/' rs
add R6c_both_wal_checks rust/src/node.rs '46s/Ok(m) if !m.is_dir() => Err(not_a("directory", d, m.file_type())),/Ok(m) if !m.is_dir() => Ok(Vec::new()),/' rs
add R8_nodelay_then_off rust/src/conn.rs '249s/let _ = s.set_nodelay(true);/let _ = s.set_nodelay(true); let _ = s.set_nodelay(false);/' rs
for m in ${MUTS:-R1_nodelay_dropped R2_ring_512_text R3_ring_slots_half_at_call R4_overflow_x4_at_call R5_idle_spin_x100 R6_wal_file_treated_empty R7_type_id_plus1 A1_half_off_by_one A2_evict_newest A3_queue_off_by_one C1_nodelay_dropped C2_ring_slots_half_at_use C3_overflow_x4_at_use C4_idle_spin_x100 C5_wal_file_treated_missing C6_ring_1024_text_overridden}; do
  git -C $W checkout -q -- rust src tools
  sed -i "${M[$m]}" $W/${F[$m]}
  [ $m = R6c_both_wal_checks ] && sed -i "${M[R6_wal_file_treated_empty]}" $W/rust/src/wal.rs
  echo "=== $m"; git -C $W diff | grep '^[-+] '
  (cd $W/rust && cargo test --release -q --test numbers 2>&1 | grep -E "test result|panicked" | head -2)
  if [ ${E[$m]} = rs ]; then
    (cd $W/rust && cargo build --release -q --bin snc_rs_server 2>&1 | grep -E "^error" | head -3)
    (cd $W && timeout 900 python3 tests/run_on_engine.py $B $CARGO_TARGET_DIR/release/snc_rs_server test_server_cli.py > /tmp/duet810/out/probes/$m.log 2>&1; echo "cli rc=$?"; grep -E "AssertionError|^ *assert|: (pass|fail)|1 pass|1 fail" /tmp/duet810/out/probes/$m.log | head -4)
  else
    cmake --build $B -j2 --target snc_server 2>&1 | grep -E "error" | head -3
    (cd $W && timeout 900 python3 tests/test_server_cli.py $B > /tmp/duet810/out/probes/$m.log 2>&1; echo "cli rc=$?"; grep -E "AssertionError|^ *assert" /tmp/duet810/out/probes/$m.log | head -4)
  fi
done
git -C $W checkout -q -- rust src tools
cmake --build $B -j2 --target snc_server 2>&1 | grep -E "error"; (cd $W/rust && cargo build --release -q --bin snc_rs_server)
git -C $W status --short | head
echo MUTDONE
