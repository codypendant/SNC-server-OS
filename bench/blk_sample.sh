#!/bin/bash
# The 10 s blktrace sample of each configuration's first R640 run (CRITERIA.md,
# R640 identity check). Run as root, detached, next to a screen runner: for
# each ID in order, waits for SCRATCH/ID/blk.go, traces DEV for 10 s, and
# writes SCRATCH/ID/blk.txt: the count of queued requests, of those carrying a
# flush or FUA flag (an F in blkparse's RWBS), and those by issuing process
# (on ext4 a journal commit by jbd2 also flushes). Then SCRATCH/ID/blk.done.
# Ends after the last ID, or when SCRATCH/stop appears.
# Usage: blk_sample.sh SCRATCH DEV ID...
set -u
S=$1 DEV=$2; shift 2
for ID in "$@"; do
  until [ -e "$S/$ID/blk.go" ]; do [ -e "$S/stop" ] && exit 0; sleep 1; done
  t=$(mktemp -d)
  (cd "$t" && blktrace -d "$DEV" -w 10 -o trace >/dev/null 2>"$S/$ID/blk.err") || echo "blktrace exit $?" >> "$S/$ID/blk.err"
  { echo "device $DEV"; date -u
    blkparse -q -i "$t/trace" -f '%a %d %C\n' 2>>"$S/$ID/blk.err" |
      awk '$1 == "Q" { n++; if ($2 ~ /F/) { f++; by[$3]++ } }
           END { printf "queued %d\nflush_or_fua %d\n", n, f; for (c in by) printf "by %s %d\n", c, by[c] }'
  } > "$S/$ID/blk.txt"
  rm -rf "$t"
  touch "$S/$ID/blk.done"
done
