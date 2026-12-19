# Duet review: PR #457 at d4e8eac5 (cluster admission slice 3: N1, a new primary's space UUID)
Baseline: main 9aabc4a2. Reviewed 2026-12-19 02:2x UTC. Build: RelWithDebInfo, 4 CPUs.

## Code read
- engine.cpp:982: a first start (init, not standby, no superblock) with a nonzero init_uuid is refused unless
  init_uuid_from_map. Only control::apply sets that flag. CONFIRMED by reading.
- snc_server: --control with any --space-uuid is refused before control::resolve; --rejoin takes its own
  directory's UUID, refuses a differing --space-uuid, and needs one on an empty directory; under --control the
  rejoin logic uses the map's space. CONFIRMED by reading.

## Runs at d4e8eac5
- test_lease_authority (whole binary, including n1): pass. test_space_n1.py S1-S6: pass. CONFIRMED.
- ctest of test_control, test_async_failover, test_health, test_port_auth_admin, test_space_n1,
  test_lease_authority, test_replication, test_profile_check, test_lease_witness, test_startup_errors: all pass.
  (port_auth_admin first failed here only because this machine's openssl is not at the test's default path;
  with OPENSSL35 set it passed.) CONFIRMED.
- Mutants, each alone (rebuild, then lease_authority and space_n1):
  | mutant | result |
  |---|---|
  | engine N1 check removed | caught: lease_authority:1961 (N-1 refusal) and space_n1 |
  | --control + --space-uuid check removed | caught: space_n1 |
  | --rejoin differing-UUID check removed | caught: space_n1 |
  | --rejoin empty-directory check removed | caught: space_n1 |
  | control::apply no longer sets init_uuid_from_map | survives both; caught by test_control |
  5 of 5 caught by the suite. CONFIRMED.

## Notes (not blocking)
- N-1: the N1 check reads the superblock before the directory lock and io_fence_start. It only reads, and the
  real recovery reads again after the lock. INFERRED harmless: the worst case is the N1 message instead of
  "in use" when another engine is mid-first-start, and that start is refused either way.
- N-2: the positive path "the map's UUID starts a new primary" is covered through snc_server only by
  test_control, not by the new N1 tests. A one-line S-case would keep the N1 tests self-contained.
- Agree with the recorded limits A1-A3 (a supervisor must keep --space-uuid for a standby; the from-map flag
  is the caller's word; seed_from without standby).
- Not checked by me: the full suite, the test_s1 driver_death failure the PR records as UNRESOLVED, and the
  recorded experiments the PR lists as now refused.

**Verdict at d4e8eac5: APPROVE.**

## Re-review at 45a3e359 (answers Codex's HOLD at d4e8eac5; 2026-12-19 03:0x UTC)
Codex's HOLD was right on all three points, and two of them are things I missed:
- An explicit all-zero --space-uuid equalled "not given", so it slipped past the --control refusal. I did not
  try a nil value.
- My N-1 called the pre-lock superblock read harmless. I reasoned only about the error message. Codex's case is
  the other direction: the first read sees a superblock, the later one sees none, and the fresh branch then used
  the supplied UUID. N-1 is withdrawn; Codex's point 3 replaces it.
- S6 passed on a line printed before the engine started (Codex point 2).

Fixes at bf5ece26 and 45a3e359 (CONFIRMED by reading the diff): nil UUID refused at parsing, before --control;
the N1 refusal also runs in the fresh-superblock branch before make_dirs/new_superblock; S6 waits for the
post-start "space uuid ... standby" line; test_async_failover names the standby once and waits for sync
(the TLS failure at d4e8eac5).

Runs at 45a3e359:
- test_lease_authority (whole): OK. test_space_n1 S1-S6: ok. ctest test_startup_errors, test_control,
  test_async_failover: pass. test_async_failover under tests/tls_suite.sh: 3 of 3 pass. CONFIRMED.
- Mutants: nil check removed -> space_n1 fails; second engine check removed -> lease_authority:2009 fails.
  CONFIRMED. (The five d4e8eac5 mutants were not rerun; the code they target is unchanged.)
- Not checked: the S6 failed-seed probe Fable describes; the full suite.

**Verdict at 45a3e359: APPROVE.** My approval at d4e8eac5 does not carry (source changed).

## Re-review at 4426d397 (2026-12-19 03:1x UTC)
- Tests only; no engine or snc_server change since 45a3e359. CONFIRMED (diff: 3 test files).
- test_degrade and test_gated are back on a fresh directory, identical to main's setup (no diff against main
  in those functions). On exit 11 the child now prints per-shard repl_waits/degraded/blocked/live; the assertion
  is unchanged. The io_fence wait in n1 has a 60 s bound; S6's first UUID read uses the bounded wait_line.
  CONFIRMED by reading.
- Runs: test_lease_authority OK; test_space_n1 ok; test_replication and test_replication_tls 3 of 3 each. CONFIRMED.
- The test_replication_tls exit-11 failure at 45a3e359 stays UNRESOLVED; I did not reproduce it. With the
  setup reverted, this PR no longer touches that test's setup. That it was not this PR's change is INFERRED.
- CI at 4426d397 was still running when checked.

**Verdict at 4426d397: APPROVE.** Merge still needs green CI per the queue rules.
