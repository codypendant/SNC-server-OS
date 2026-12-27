    Finished `release` profile [optimized] target(s) in 0.00s
     Running tests/differential.rs (/tmp/duet770/t770/release/deps/differential-f0701cf9c6d18341)

running 1 test
test several_shards_answer_as_the_cxx_engine ... FAILED

failures:

---- several_shards_answer_as_the_cxx_engine stdout ----

thread 'several_shards_answer_as_the_cxx_engine' (26117) panicked at tests/differential.rs:152:9:
assertion `left == right` failed: kind 2 for 0100000100010000-0000000000000002 at shard 1
  left: false
 right: true
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    several_shards_answer_as_the_cxx_engine

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 3 filtered out; finished in 0.18s

error: test failed, to rerun pass `--test differential`
