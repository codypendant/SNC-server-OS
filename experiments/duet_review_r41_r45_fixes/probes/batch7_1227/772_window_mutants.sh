#!/bin/bash
# Duet mutants of the kept 2 MiB window check in rust/src/wal.rs (scan); run recovery tests each.
cd /tmp/duet772b/w772/rust
export CARGO_TARGET_DIR=/tmp/duet772b/t772
L='        if let Some(at) = valid_record_after(&buf, end + MAX_FLUSH) {'
for m in off x2 x4 x1G; do
  git checkout -q -- src/wal.rs
  case $m in
    off) R='        if let Some(at) = None::<usize> {' ;;
    x2)  R='        if let Some(at) = valid_record_after(\&buf, end + 2 * MAX_FLUSH) {' ;;
    x4)  R='        if let Some(at) = valid_record_after(\&buf, end + 4 * MAX_FLUSH) {' ;;
    x1G) R='        if let Some(at) = valid_record_after(\&buf, end + (1 << 30)) {' ;;
  esac
  python3 - "$m" <<PY
import sys
p='src/wal.rs'; s=open(p).read()
old='''$L'''
new='''$R'''.replace('\\\\&','&')
assert s.count(old)==1; open(p,'w').write(s.replace(old,new))
PY
  echo "== mutant $m: $(git diff --stat | tail -1)"
  cargo test --release -j2 --test recovery 2>&1 | grep -E "^test |^test result|panicked" 
done
git checkout -q -- src/wal.rs; git status --short
