# Duet review: PR 773 at 5bc42c92 (RESOURCES, GAUGES, AUDIT, HEALTH, STATUS), stacked on 772
Head checked with gh api at start and end: 5bc42c9233eddf1f5419de600ea1525d3b321879. Contains 772's head c8ea392f.
Codex: no verdict at any 773 head found in issue comments.

## Verdict: APPROVE (one note)

## Earlier findings at 201d09fc
- F1 flaky `the_admin_port_answers_as_the_cxx_engine`: FIXED as far as runs show. 12/12 sequential runs with an extra busy loop
  (load 3.3-4.6 from the other review plus ours), then 12/12 more with 3 copies in parallel (4 rounds). 24/24 pass.
  Inference: earlier rate was 1/10 at 201d09fc, so 24 clean runs make a remaining flake unlikely but do not exclude it.
  The fix stops comparing `stall_shard` and `adm_half_hw` for shards that are not stuck; the stuck case still checks shard 1 by number.
- F2 refused_pending / wal_buffer_cap one buffer short: FIXED, shown by run. Both mutants now fail
  `refusals_are_counted_as_the_cxx_engine_counts_them` (cap mutant also fails the admin test).
  Extra mutants also caught: cap without spare buffer, refused_waiter not counted, refused_wal_buffer not counted,
  pending_peak not kept, waiters_peak not kept.
- F3 `DEBUG STALL` wording: FIXED. The admin test sends "DEBUG STALL", "DEBUG STALL ", "DEBUG X", "DEBUG ", "DEBUG"
  to both engines with --debug-admin and asserts equal replies; it passed every run. Code read: Rust answers "NO unknown request";
  C++ (tools/snc_server.cpp 1970, 2201) answers the same for these lines.

## Note (not blocking)
- N1: mutant "wal_buffer_cap without the buffer in flight" passes both tests. C++ counts it (storage.h:353 active_cap_ + flushing_cap_),
  but no test reads the gauge while a flush is in flight. Low risk.
- Known by design: Rust answers "NO DEBUG <verb> ... is not built yet" for C++ debug verbs not yet built (e.g. REPL-PAUSE), where C++ answers OK or its own usage line.

## Ran (counts)
- `SNC_REQUIRE_DIRECT=1 cargo test --release`: 146 passed, 0 failed.
- Differential vs C++ (seed 1): 7/7. Cross-engine: 6/6. Ring vs ring_script: 1/1.
- Repeats: probes/5bc42c92_repeat.log (12), probes/5bc42c92_repeat_parallel3.log (12).
- Mutants: probes/773_mutants.sh, probes/5bc42c92_mutants.log (8 mutants, 7 caught).

## Not run
clippy/fmt; differential seeds 2, 3; Python process tests on both engines; durability jobs.
