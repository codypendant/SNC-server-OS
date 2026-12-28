#!/bin/bash
# usage: mutrs.sh HEAD NAME FILE OLD NEW [test cmd...]; default test: run_on_engine test_server_cli on Rust
set -u
head=$1; name=$2; file=$3; old=$4; new=$5; shift 5
W=/tmp/duet775b/w$head
cd $W
python3 -I - "$file" "$old" "$new" <<'PY'
import sys; p,o,n=sys.argv[1:]; s=open(p).read(); assert s.count(o)==1,(p,s.count(o)); open(p,'w').write(s.replace(o,n))
PY
[ $? -eq 0 ] || exit 9
git diff > /tmp/duet775b/out/probes/mut_${head}_${name}.diff
(cd rust && CARGO_TARGET_DIR=/tmp/duet775b/t$head cargo build --release -j2 --bin snc_rs_server -q 2>&1 | tail -3)
cp /tmp/duet775b/t$head/release/snc_rs_server /tmp/duet775b/rsmut
git checkout -q HEAD -- "$file"
if [ $# -eq 0 ]; then set -- python3 tests/run_on_engine.py /tmp/duet775b/build /tmp/duet775b/rsmut test_server_cli; fi
TMPDIR=/tmp/duet775b/tmp timeout 1500 "$@" > /tmp/duet775b/out/probes/mut_${head}_${name}.log 2>&1; rc=$?
(cd rust && CARGO_TARGET_DIR=/tmp/duet775b/t$head cargo build --release -j2 --bin snc_rs_server -q 2>&1 | tail -3)
cmp -s /tmp/duet775b/t$head/release/snc_rs_server /tmp/duet775b/rs$head && echo "(restored build matches rs$head)" || echo "(restored build differs from rs$head: rebuilt)"
echo "MUTANT $head/$name exit=$rc (nonzero = caught)"; grep -n "AssertionError\|Error\|assert" /tmp/duet775b/out/probes/mut_${head}_${name}.log | head -3
