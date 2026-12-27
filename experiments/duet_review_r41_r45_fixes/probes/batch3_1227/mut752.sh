#!/bin/bash
# usage: mut752.sh name file 'perl-expr'
cd /tmp/duet746/w752
perl -0pi -e "$3" "$2"
if git diff --quiet; then echo "$1: NOT APPLIED"; exit; fi
out=$(python3 rust/parity/extract.py); rc=$?
echo "$1: rc=$rc $(echo "$out" | head -3 | cut -c1-200)"
git checkout -q -- .
