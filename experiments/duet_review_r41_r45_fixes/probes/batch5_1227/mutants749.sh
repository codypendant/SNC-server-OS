#!/bin/bash
# Duet mutants for PR 749's waiter budget. Each mutant is applied with sed in /tmp/duet749b/w749, the focused tests run,
# and the tree is restored with git checkout. A mutant is KILLED if any test fails.
W=/tmp/duet749b/w749/rust; export CARGO_TARGET_DIR=/tmp/duet749b/target749 TMPDIR=/tmp/duet749b/tmp
cd $W || exit 9
mut(){ name=$1; file=$2; from=$3; to=$4
  grep -qF -- "$from" $file || { echo "$name: PATTERN NOT FOUND"; return; }
  python3 -I -c 'import sys; p,f,t=sys.argv[1:4]; s=open(p).read(); assert s.count(f)>=1; open(p,"w").write(s.replace(f,t))' $file "$from" "$to"
  out=$(cargo test -j2 --release --lib --test admission --test server --test cli --test u7 --test commit 2>&1)
  fails=$(echo "$out" | grep -E "^test .* FAILED$|^error" | head -5 | tr '\n' ';')
  if echo "$out" | grep -qE "test result: FAILED|^error"; then echo "$name: KILLED by $fails"; else echo "$name: SURVIVED"; fi
  git -C /tmp/duet749b/w749 checkout -q -- rust; }
mut M1_no_budget_check src/shard.rs 'if waiter != 0 && self.stats.waiters != 0 && self.stats.waiter_bytes + waiter > self.admission.waiter_bytes {' 'if false {'
mut M2_cost_ignores_result src/shard.rs 'let cost = WAITER + p.reply.result.len() as u64;' 'let cost = WAITER;'
mut M3_reads_not_admitted src/shard.rs 'if waits && !self.admit(' 'if false && !self.admit('
mut M4_tombstone_not_held src/shard.rs '        self.tombstones.push_back((id, lsn));
        self.hold(WAITER);' '        self.tombstones.push_back((id, lsn));'
mut M5_refuse_when_empty src/shard.rs 'if waiter != 0 && self.stats.waiters != 0 && ' 'if waiter != 0 && '
mut M6_flag_not_wired src/bin/snc_rs_server.rs 'admission: flags.admission, ' ''
mut M7_ge_not_gt src/shard.rs 'self.stats.waiter_bytes + waiter > self.admission.waiter_bytes' 'self.stats.waiter_bytes + waiter >= self.admission.waiter_bytes'
mut M8_mutation_reserves_no_result src/shard.rs 'Some((_, op)) if opts.durability == Durability::Durable => WAITER + op.max_result as u64,' 'Some((_, _op)) if opts.durability == Durability::Durable => WAITER,'
mut M9_delete_reserves_one src/shard.rs 'let waiters = if opts.durability == Durability::Durable { 2 } else { 1 };' 'let waiters = 1;'
git -C /tmp/duet749b/w749 status --short
