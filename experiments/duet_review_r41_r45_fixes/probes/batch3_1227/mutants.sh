#!/bin/bash
# Each mutant: worktree, file, sed expression, tests to run. Applies, runs, restores with git checkout.
run() {
  local w=$1 f=$2 expr=$3 name=$4; shift 4
  cd /tmp/duet747/w$w/rust || return
  sed -i "$expr" "$f"
  if git diff --quiet -- "$f"; then echo "$name: SED DID NOT APPLY"; return; fi
  out=$(CARGO_TARGET_DIR=/tmp/duet747/t$w SNC_SHIM=/tmp/duet747/shim/slowio.so timeout 600 cargo test -j2 --release "$@" 2>&1)
  failed=$(echo "$out" | grep -E "^test .* FAILED|panicked at|error\[" | head -4)
  if echo "$out" | grep -qE "test result: FAILED|error: could not compile|error\["; then echo "$name: CAUGHT"; echo "$failed" | sed 's/^/    /'; else echo "$name: SURVIVED"; fi
  git checkout -q -- "$f"
}
run 747 src/conn.rs '301s/c.eof \&\& c.owed == 0 \&\& c.unread() == 0/c.eof \&\& c.unread() == 0/' M747a_close_with_answers_owed -- --test-threads=2
run 747 src/conn.rs '254s/c.unread() > OUT_SOFT/false/' M747b_no_soft_limit -- --test-threads=2
run 747 src/bin/snc_rs_server.rs '111s/pending.is_empty() \&\& //' M747c_sleep_with_pending --test server
run 749 src/wal.rs '564a\        self.durable_lsn = self.next_lsn - 1;' M749b_ack_at_handoff -- --test-threads=2
run 749 src/shard.rs '391s/self.wal.durable_lsn()/self.wal.durable_lsn() + 1/' M749c_ready_one_early -- --test-threads=2
run 749 src/shard.rs '383s/lsn <= self.wal.durable_lsn()/lsn > 0/' M749d_tombstone_early -- --test-threads=2
run 749 src/wal.rs '613s/let _ = t.join();/drop(t);/' M749e_drop_without_join -- --test-threads=2
