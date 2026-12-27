#!/bin/bash
# For each tests/vectors/*.hex: change one hex digit on a random data line, run test_format_vectors, restore.
W=/tmp/duet741/w741; B=/tmp/duet741/b741
cd $W
for f in tests/vectors/*.hex; do
  n=$(grep -vn '^#' $f | cut -d: -f1 | shuf -n1 --random-source=<(yes))
  python3 -I - "$f" "$n" <<'PY'
import sys
p,n=sys.argv[1],int(sys.argv[2])
L=open(p).read().split('\n')
s=L[n-1]; i=len(s)//2
c=s[i]; d='0' if c!='0' else '1'
L[n-1]=s[:i]+d+s[i+1:]
open(p,'w').write('\n'.join(L))
PY
  $B/test_format_vectors > /tmp/duet741/flip.log 2>&1; rc=$?
  echo "$f line $n: rc=$rc $(head -1 /tmp/duet741/flip.log | cut -c1-120)"
  git checkout -q -- $f
done
git status --short tests/vectors
