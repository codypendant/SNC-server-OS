#!/bin/bash
# Duet #794 mutants: each applied to a clean copy of the head in /tmp/duet794/wtm, Rust built, tests run.
cd /tmp/duet794/wtm || exit 1
export CARGO_TARGET_DIR=/tmp/duet794/targetm
run() {
  name=$1; file=$2; from=$3; to=$4; extra=$5
  git checkout -q -- rust
  python3 - "$file" "$from" "$to" <<'PY'
import sys
p, a, b = sys.argv[1:]
s = open(p).read()
assert s.count(a) == 1, (p, a, s.count(a))
open(p, "w").write(s.replace(a, b))
PY
  (cd rust && cargo build --release -q --bin snc_rs_server 2>&1 | tail -3)
  cli=$(timeout 900 python3 tests/run_on_engine.py /tmp/duet794/build /tmp/duet794/targetm/release/snc_rs_server test_server_cli.py 2>&1 | tail -1)
  ex=""
  if [ -n "$extra" ]; then ex=$(cd rust && eval "$extra" 2>&1 | grep -E "^test result|FAILED|panicked" | sort | uniq -c | tr '\n' ' '); fi
  echo "$name | cli: $cli | extra: ${ex:-none}"
}






run M7-admin-os-error rust/src/bin/snc_rs_server.rs '{at}: {}", strerror(&e));' '{at}: {e}");'

git checkout -q -- rust
# Note: the first run also had M1-M6 and M8 (see mutants.out); this file was trimmed to rerun M7, whose first
# pattern matched twice (the assert stopped it, so its first "pass" line in mutants.out is void).
# M1 'if sb.term == u64::MAX {' -> 'if false && sb.term == u64::MAX {'   (shard.rs)
# M2 -> 'if sb.term >= u64::MAX - 1 {'; M3 message "the superblock term is not valid"; M4 flags.rs port 7000
# M5 'if block.is_none() {' -> 'if true {'; M6 -> 'if block.is_some() {'
# M8 die(): strerror(&e) -> snc_core::wal::errno(&e)
