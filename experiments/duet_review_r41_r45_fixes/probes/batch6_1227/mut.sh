#!/bin/bash
# usage: mut.sh NAME FILE PYTHON_REPLACE_OLD PYTHON_REPLACE_NEW -- test command...
set -u
name=$1; file=$2; old=$3; new=$4; shift 5
cd /tmp/duet774/w777
python3 - "$file" "$old" "$new" <<'PY'
import sys; p,o,n=sys.argv[1:]; s=open(p).read(); assert s.count(o)==1,(p,s.count(o)); open(p,'w').write(s.replace(o,n))
PY
export CARGO_TARGET_DIR=/tmp/duet774/target
(cd rust && cargo build --release -j2 --bin snc_rs_server -q 2>&1 | tail -3)
"$@" > /tmp/duet774/out/probes/mut_$name.log 2>&1; rc=$?
git checkout -q -- "$file"
echo "MUTANT $name test exit=$rc (nonzero = caught)"
