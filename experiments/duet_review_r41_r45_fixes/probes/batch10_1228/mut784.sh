#!/bin/bash
# usage: mut784.sh NAME  ; mutant edits given as python in MUT env (operates on rust/src/lease.rs text s)
name=$1; W=/tmp/duet775c/w784; O=/tmp/duet775c/out/probes
export CARGO_TARGET_DIR=/tmp/duet775c/tm784 CARGO_BUILD_JOBS=2 TMPDIR=/tmp/duet775c/tmp
cd $W
python3 -I -c "
import os
p='rust/src/lease.rs'; s=open(p).read(); s0=s
$MUT
assert s!=s0; open(p,'w').write(s)" || exit 9
git diff > $O/mut784_$name.diff
{
cd rust; cargo build --release --bin snc_rs_server 2>&1 | grep -E "^error" ; cp $CARGO_TARGET_DIR/release/snc_rs_server /tmp/duet775c/rsm
echo "--- cargo test --release"; cargo test --release 2>&1 | grep -E "^test .*FAILED|test result: FAILED|panicked" | head -8; echo "rc=${PIPESTATUS[0]}"
echo "--- faults server"; cargo test --release --features faults --test server 2>&1 | grep -E "FAILED|test result" | head -4
cd ..; echo "--- test_server_cli on mutant"; timeout 1500 python3 tests/run_on_engine.py /tmp/duet775c/build /tmp/duet775c/rsm test_server_cli.py 2>&1 | grep -E "Error|assert|pass|fail" | tail -4
} > $O/mut784_$name.log 2>&1
git checkout -q -- rust/src/lease.rs; git status -s
echo "== $name"; cat $O/mut784_$name.log
