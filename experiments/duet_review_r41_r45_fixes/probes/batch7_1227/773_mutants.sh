#!/bin/bash
# Duet mutants for PR 773 gauges; each runs the two admin-port differential tests (needs SNC_CXX_SERVER).
cd /tmp/duet772b/w773/rust
export CARGO_TARGET_DIR=/tmp/duet772b/t773 SNC_CXX_SERVER=/tmp/duet772b/build/snc_server TMPDIR=/tmp/duet772b/tmp
mkdir -p $TMPDIR
mut() { # name file old new
  git checkout -q -- src
  python3 -I -c '
import sys; p,o,n=sys.argv[1:4]; s=open(p).read(); assert s.count(o)==1,(p,o); open(p,"w").write(s.replace(o,n))' "$2" "$3" "$4" || { echo "PATCH FAIL $1"; return; }
  echo "== $1"
  cargo test --release -j2 --test differential -- --ignored --exact the_admin_port_answers_as_the_cxx_engine refusals_are_counted_as_the_cxx_engine_counts_them 2>&1 | grep -E "^test |panicked|^test result|error\[" | head -6
}
mut MB_refused_pending_not_counted src/bin/snc_rs_server/worker.rs 'self.refused_pending += 1;' ''
mut MF_cap_one_buffer_short src/wal.rs 'let buffers = 1 + self.full.len()' 'let buffers = self.full.len()'
mut MF2_cap_without_flushing src/wal.rs ' + usize::from(self.flushing.is_some());' ';'
mut MF3_cap_without_spare src/wal.rs ' + usize::from(self.spare.is_some())' ''
mut MW_refused_waiter_not_counted src/shard.rs 'self.stats.refused_waiter += 1;' ''
mut MV_refused_wal_buffer_not_counted src/shard.rs 'self.stats.refused_wal_buffer += 1;' ''
mut MP_pending_peak_not_kept src/bin/snc_rs_server/worker.rs 'self.pending_peak = self.pending_peak.max(self.pending);' ''
mut MK_waiters_peak_not_kept src/shard.rs 'self.stats.waiters_peak = self.stats.waiters_peak.max(self.stats.waiters);' ''
git checkout -q -- src; git status --short
echo ALLDONE
