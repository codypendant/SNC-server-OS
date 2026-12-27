    Finished `release` profile [optimized] target(s) in 0.00s
     Running tests/differential.rs (/tmp/duet770/t771/release/deps/differential-f0701cf9c6d18341)

running 1 test
test in_memory_it_answers_as_the_cxx_engine ... FAILED

failures:

---- in_memory_it_answers_as_the_cxx_engine stdout ----

thread 'in_memory_it_answers_as_the_cxx_engine' (20582) panicked at tests/differential.rs:509:9:
assertion `left == right` failed: 1 shards, step 380: kind 3 op 1002, ExecOptions { expected_version: 0, durability: Applied, allow_undurable: false }
  left: (Ok, 0, 3, Some(true), [], false)
 right: (Ok, 0, 3, Some(false), [], false)
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    in_memory_it_answers_as_the_cxx_engine

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 4 filtered out; finished in 0.21s

error: test failed, to rerun pass `--test differential`
