#!/bin/bash
# Duet: PR 808 mutants (none changes the text numbers.rs looks for). Each: numbers.rs, test_server_cli.py on Rust,
# and the admin probe on that build.
W=/tmp/duet807/w808m; R=$W/rust
export CARGO_TARGET_DIR=/tmp/duet807/t808m CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2
A=src/bin/snc_rs_server/admin.rs
declare -A F M
F[A1_half_off_by_one]=$A;    M[A1_half_off_by_one]='49s/all.len() >= self.max/all.len() > self.max/'
F[A2_evict_newest]=$A;       M[A2_evict_newest]='57s/all.pop_front()/all.pop_back()/'
F[A3_queue_off_by_one]=$A;   M[A3_queue_off_by_one]='401s/before > QUEUE_MAX/before >= QUEUE_MAX/'
F[A4_failed_mod_ignored]=src/conn.rs; M[A4_failed_mod_ignored]='355s/.expect("epoll_ctl");/.ok();/'
F[A5_failed_add_ignored]=src/conn.rs; M[A5_failed_add_ignored]='256s/self.epoll.add(s.as_raw_fd(), EPOLLIN, id.0)?;/let _ = self.epoll.add(s.as_raw_fd(), EPOLLIN, id.0);/'
F[A6_backlog_128_text_kept]=src/bin/snc_rs_server.rs; M[A6_backlog_128_text_kept]='s/set_backlog(&l, 256).map(|()| l)/set_backlog(\&l, 256).and_then(|()| set_backlog(\&l, 128)).map(|()| l)/'
for m in A1_half_off_by_one A2_evict_newest A3_queue_off_by_one A4_failed_mod_ignored A5_failed_add_ignored A6_backlog_128_text_kept; do
  git -C $W checkout -q -- rust
  sed -i "${M[$m]}" $R/${F[$m]}
  echo "=== $m"; git -C $W diff | grep '^[-+] '
  (cd $R && cargo build --release -q --bin snc_rs_server 2>&1 | grep -E "^error" ; cargo test --release -q --test numbers 2>&1 | grep -E "test result|panicked")
  (cd $W && timeout 900 python3 tests/run_on_engine.py /tmp/duet807/build $CARGO_TARGET_DIR/release/snc_rs_server test_server_cli.py 2>&1 | grep -E "pass|fail|Error|assert" | head -5)
  (cd /tmp/duet807/out/probes && timeout 300 python3 p808_admin.py /tmp/duet807/build $CARGO_TARGET_DIR/release/snc_rs_server 2>&1 | grep -E "burst300|stalled|half_lines|Error" | cut -c1-230)
done
git -C $W checkout -q -- rust
echo MUTDONE
