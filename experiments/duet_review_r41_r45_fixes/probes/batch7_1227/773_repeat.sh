#!/bin/bash
# Run the admin and refusal tests N times with one busy loop for extra CPU load; logs load each run.
B=/tmp/duet772b/t773/release/deps/differential-f0701cf9c6d18341
export SNC_CXX_SERVER=/tmp/duet772b/build/snc_server TMPDIR=/tmp/duet772b/tmp
mkdir -p $TMPDIR
( while :; do :; done ) & HOG=$!
cd /tmp/duet772b/w773/rust
for i in $(seq ${1:-12}); do
  echo "run $i load $(cut -d' ' -f1 /proc/loadavg)"
  $B --ignored --exact the_admin_port_answers_as_the_cxx_engine refusals_are_counted_as_the_cxx_engine_counts_them 2>&1 | grep -E "^test |panicked|^test result" | tr '\n' ' '; echo
done
kill $HOG
