#!/bin/bash
# usage: m759.sh <name> <delay_ms> : the client closes a refused KEEP link <delay_ms> late, on another thread
cd /tmp/duet757/w759
git checkout -q -- tools/ha.h
python3 - "$2" <<'PY'
import sys
p='tools/ha.h'; s=open(p).read()
old='    if (!ok && fd >= 0) close_rst(fd);\n    if (!ok) return -1;'
assert old in s
s=s.replace(old,'    if (!ok && fd >= 0) std::thread([fd] { std::this_thread::sleep_for(std::chrono::milliseconds(%s)); close_rst(fd); }).detach();\n    if (!ok) return -1;' % sys.argv[1])
open(p,'w').write(s)
PY
git diff tools/ha.h > /tmp/duet757/out/probes/mutant759_$1.diff
cmake --build build -j2 --target test_tls_keep > /dev/null 2>&1 || { echo BUILD FAIL; exit 1; }
f=0; for i in 1 2 3 4 5; do ./build/test_tls_keep conn > /tmp/duet757/out/probes/mutant759_$1.run$i.log 2>&1 || f=$((f+1)); done
echo "$1: $f/5 failed; $(grep -h -m1 'CHECK' /tmp/duet757/out/probes/mutant759_$1.run*.log | sort | uniq -c | head -3)"
git checkout -q -- tools/ha.h
