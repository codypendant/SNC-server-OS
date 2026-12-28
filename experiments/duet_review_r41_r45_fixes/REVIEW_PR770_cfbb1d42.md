# Duet review: PR #770 "several shards in one server" at cfbb1d426ff56da22467c792f0c31e574eff9970

Slice: claude/rust-commit-thread (b27f8769) ... claude/rust-shards (cfbb1d42). Fix commit since the hold: 180c2c01.
Head checked at start and end with gh api: cfbb1d42 both times.
Codex: no "Codex independent review" comment on #770 (none on any head of it).

## Verdict: APPROVE cfbb1d42 (with two low notes, not blocking)

## Earlier findings (Duet hold at ec265283)
- F1 shard panic leaves the process half alive: FIXED, by run. Mechanism: a panic hook in snc_rs_server main() that calls the default hook, then std::process::abort().
  Probe (probes/duet_crash.rs + probes/duet_panic.patch.sh): mutant where shard 1 panics on a call with expected_version 777777,
  under continuous cross-shard deposit load on every port pair.
  With the fix (3 cases, 2 runs + 1 recorded): 2 shards trigger forwarded via port 0: SIGABRT (status 6) 16 ms after the trigger;
  3 shards trigger direct on port 1: SIGABRT 8 ms; 4 shards forwarded via port 3: SIGABRT 215 ms. All ports closed; every client
  (12 in the 4-shard case) got EOF/reset within ~0.5 s of load start + trigger; panic message printed. (probes/crash_with_fix.txt)
  Fix removed (hook deleted, same mutant): 3 shards: still running after 10 s, ports 0 and 2 still accept, clients on
  them kept getting answers; 2 shards: trigger request never answered (60 s read timeout), port 0 alive; the 4-shard run only
  ended with SIGABRT after ~46 s (cause not investigated). Probe fails 3/3. (probes/crash_without_fix.txt)
  Regression test: NONE. With the hook removed the whole non-ignored suite still passes (138 passed, 0 failed;
  probes/suite_without_fix.txt). By grep, no ignored test or Python test injects a shard panic either (inferred, not run without fix).
  The PR comment says it was "checked by hand". -> N-A below.
- F2 next_lease: FIXED, by run. snc_ctl high-water after start and after restart, 1-4 shards, C++ and Rust: next_lease = lease_lo + N
  on both engines in all 16 cases (probes/f2_highwater_770.txt). New unit assert in shards.rs checks 4, 2, 3.
- F3 empty wal/s256, s1000: FIXED, by run. Both engines refuse s256, s1000, s65536, s0002, s2 as unknown entries
  (C++ exit 134, Rust exit 1; probes/f3_streams_770.txt). Test added for s256 only.
- N1 --port 65535 line: code now prints port + shards - 1 as u32 (read, not run).
- README "every stream present": true for Rust by run (record on shard 0 only, wal/s001 removed: Rust refuses "WAL stream s001 is missing").
  C++ starts there and recreates s001 (probes/n_readme_stream_770.txt): Rust is stricter. Not listed under "where it still differs" - note only.
- Two mutants (range sharding; near-create not flagged forwarded) caught only by the ignored differential test: unchanged
  (tests touching owner() unchanged; inferred, mutants not rebuilt). The differential test runs in CI (rust.yml), so covered there.

## New notes (low)
- N-A: no automated test holds the abort-on-panic behaviour; deleting the 5-line hook passes every test. Suggest a test like the probe
  (a `faults`-feature panic point on one shard, assert SIGABRT and all ports close).
- N-B: empty stream directories beyond the shard count: Rust accepts an empty wal/s002 added to a 2-shard directory, and keeps empty
  s002/s003 after a 4 -> 2 restart with no records. C++ on its own directory refuses the first ("WAL stream without a shard under an
  unchanged slot map", exit 134) and removes s002/s003 on the second. C++ opening the Rust-left directories runs fine (probes/f4_cross_770.txt,
  probes/f3b_shrink_770.txt). No records involved; why C++ treats its own directory differently is inferred (its slot-map state), not traced.

## Ran (at cfbb1d42; C++ Release build of the same tree, OpenSSL from /home/user/openssl-3.5.10 read-only)
- fmt --check OK; clippy -D warnings with and without faults: clean.
- cargo test --release (SNC_REQUIRE_DIRECT=1): 138 passed, 0 failed, 18 ignored. faults placement + init_crash: 2 passed.
- Ignored: cross_engine 6 passed; ring 1 passed; differential seeds 1,2,3: 4 passed each.
- Python process tests (run_on_engine.py): 3 pass, 52 not yet, 7 start no server, rc 0.
- Probes above.

## Not run
- durability job (dm-log-writes, c7), placement on XFS/btrfs, loom, benches.
- Panic in non-shard threads (wal-sync, admin): inferred covered by the same process-wide hook, not run.
- The two sharding mutants were not rebuilt at this head.
