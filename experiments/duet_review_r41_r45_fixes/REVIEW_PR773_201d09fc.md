# Duet review: PR 773 "RESOURCES, GAUGES, AUDIT and the rest of HEALTH and STATUS"

- Head reviewed: 201d09fc2ea873be4f940378e0d5d6c29876b9a1 (rechecked 22:45 UTC). Started at e7bba87f; the head moved
  (merge of PR 756 and the new 772 writer; slice change only in wal.rs Stats). Both heads run.
- Codex: no verdict on 773.
- Verdict at 201d09fc: FINDINGS.

## Ran (counts)
- Duet probe (probes/duet_admin.rs): 35 admin lines x 3 configs (2 shards with budgets and debug; 1 shard; 3 shards
  debug) against C++ snc_server on the same state. Keys and order identical for HEALTH, STATUS, RESOURCES, GAUGES,
  GAUGES n, AUDIT and odd spellings (trailing space, \r, tab, +1, 01, huge numbers, bad AUDIT names, PROMOTE, KEEP).
  GAUGES counted values equal after refusals (refused_pending=5 on both), wal_buffer_cap and flush counts equal.
  Differences: only the 3 DEBUG lines (below) and HEALTH main_ms / ckpt_last_ms / ckpt_done (documented: no
  checkpoints, main_ms 0).
- Suites at 201d09fc: cargo test --release 145 passed 0 failed; cross_engine 6/6; differential seed 1 6/6.
  At e7bba87f: 143/0, 6/6, differential seeds 1-2: 11 passed 1 failed (the admin test, see F1).
  Python on both engines: test_server_cli and test_listen_exposure l3_audit pass on Rust; all 6 rows pass on C++.
- the_admin_port_answers_as_the_cxx_engine repeated: e7bba87f 4 of 8 failed under load (stall_shard 1 vs 0;
  adm_half 1 vs 0); 201d09fc 1 of 10 failed (stall_shard).
- Mutants (flaky keys ignored in a local copy of the test): gauge name order swapped, AUDIT leading dot allowed,
  waiters_peak never raised, in-memory delete keeps a tombstone: caught. refused_pending not counted: SURVIVES the PR
  tests (caught by the Duet probe). wal_buffer_cap one buffer short: SURVIVES the PR tests (caught by the probe:
  4194304 vs 2097152).

## Findings
F1 (flaky test): the admin test compares HEALTH stall_shard and adm_half exactly; both are timing values. C++ picks
stall_shard by the largest stall in ns, Rust by ms, so when every stall is under 1 ms C++ can say 1 and Rust 0
(snc_server.cpp:1799-1810 vs admin.rs health()). Fix the comparison or the rule.
F2 (test gap): no admin comparison runs with refusals or several WAL buffers, so the refusal counters and
wal_buffer_cap_bytes are compared only at values both engines get by default.
F3 (wording, low): with --debug-admin, "DEBUG STALL" (no args), "DEBUG X" and "DEBUG " answer "NO DEBUG ... is not
built yet"; C++ answers "NO unknown request". DEBUG STALL is built, so that text is wrong.

## Not run
clippy/fmt, faults, loom/ring, differential seeds 2-3 at 201d09fc, the full Python process suite, AUDIT racing a
rename of --audit-dir, admin-port eviction limits (256 half-open, 64 out) against C++.
