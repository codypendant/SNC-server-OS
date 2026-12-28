#!/bin/bash
# usage: mut786.sh NAME  (python edits in mut786.py)
set -u
name=$1; shift; extra="$*"; tag=${name}${extra:+_${extra// /_}}
cd /tmp/duet775b/w786
python3 -I /tmp/duet775b/scripts/mut786.py "$name" $extra || exit 9
git diff --stat
cmake --build /tmp/duet775b/build -j2 --target test_late_copy > /tmp/duet775b/out/probes/mut786_${tag}_build.log 2>&1 || { echo BUILD FAIL; git checkout -q HEAD -- src/net/client.cpp tests/test_late_copy.cpp; exit 8; }
(cd /tmp/duet775b/w786 && TMPDIR=/tmp/duet775b/tmp timeout 300 /tmp/duet775b/build/test_late_copy) > /tmp/duet775b/out/probes/mut786_${tag}.log 2>&1; rc=$?
git diff > /tmp/duet775b/out/probes/mut786_${tag}.diff
git checkout -q HEAD -- src/net/client.cpp tests/test_late_copy.cpp
echo "MUTANT $tag test_late_copy exit=$rc (nonzero = caught)"; grep -n "FAIL\|CHECK" /tmp/duet775b/out/probes/mut786_${tag}.log | head -5
