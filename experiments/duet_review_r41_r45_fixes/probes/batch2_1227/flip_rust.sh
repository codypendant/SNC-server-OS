#!/bin/bash
# For each vector file the Rust test reads: change one hex digit on K random data lines (one at a time), run
# cargo test --test format_vectors, restore. Prints which flips the Rust test caught.
W=/tmp/duet741/w741; K=${K:-4}
cd $W
for f in object_id superblock wal_plain wal_torn client wal; do
  p=tests/vectors/$f.hex
  for n in $(grep -vn '^#' $p | cut -d: -f1 | shuf -n$K); do
    python3 -I - "$p" "$n" <<'PY'
import sys
p,n=sys.argv[1],int(sys.argv[2])
L=open(p).read().split('\n'); s=L[n-1]; i=len(s)//2
L[n-1]=s[:i]+('0' if s[i]!='0' else '1')+s[i+1:]
open(p,'w').write('\n'.join(L))
PY
    label=$(head -n $n $p | grep '^#' | tail -1 | cut -c1-60)
    (cd rust && CARGO_TARGET_DIR=/tmp/duet741/t741 cargo test --release -q -j2 --test format_vectors > /tmp/duet741/rflip.log 2>&1); rc=$?
    echo "$f line $n [$label]: rc=$rc $(grep -o 'test result:.*passed; [0-9]* failed' /tmp/duet741/rflip.log)"
    git checkout -q -- $p
  done
done
git status --short tests/vectors
