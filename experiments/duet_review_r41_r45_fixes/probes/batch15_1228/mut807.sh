#!/bin/bash
# Duet: PR 807 mutants. Each applied to a clean copy of paxos.rs, witness tests run, then my durability probe.
W=/tmp/duet807/w807m/rust; F=$W/src/witness/paxos.rs
export CARGO_TARGET_DIR=/tmp/duet807/t807m CARGO_BUILD_JOBS=2 SNC_CXX_WITNESS=/tmp/duet807/build/snc_witness TMPDIR=/dev/shm
declare -A M
M[M1_wrong_message]='s/step("rename to", &self.path/step("rename", \&self.path/'
M[M2_swallow_failed_save]='s/write().unwrap_or_else(|failed| cannot_save(failed));/let _ = write();/'
M[M3_os_error_number]='204s/strerror(&e)/e/'
M[M4_continue_after_dir_fsync]='119s/sync_dir(&self.path, hit)/{ let _ = sync_dir(\&self.path, hit); Ok(()) }/'
M[M5_link_create_swapped]='s/let appeared = e.kind() == io::ErrorKind::AlreadyExists;/let appeared = e.kind() != io::ErrorKind::AlreadyExists;/'
for m in M1_wrong_message M2_swallow_failed_save M3_os_error_number M4_continue_after_dir_fsync M5_link_create_swapped; do
  git -C $W checkout -q -- src/witness/paxos.rs
  sed -i "${M[$m]}" $F
  echo "=== $m: $(git -C $W diff --stat | tail -1)"
  git -C $W diff | grep '^[-+] ' 
  (cd $W && cargo test --release --test witness -- --ignored --test-threads=2 \
     a_failed_save_stops_alike the_same_starts_are_refused 2>&1 | grep -E "^test |test result|error\[")
  RS_WITNESS=$CARGO_TARGET_DIR/release/snc_rs_witness timeout 300 python3 -I /tmp/duet807/out/probes/p807_saves.py debug-rename debug-dir-fsync 2>&1 | grep snc_rs_witness
done
git -C $W checkout -q -- src/witness/paxos.rs
echo MUTDONE
