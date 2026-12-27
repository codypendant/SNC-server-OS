# Duet review: PR #742 "Rust Stage 0c: snc_server's command line, admin port and process-test runner on snc_rs_server"

- **Head reviewed:** `90d7153e93830d2358ad586b0f98f80016077430` (rechecked just before finishing). Moved during review
  b746a151 -> a2f6ffd3 -> 90d7153e. a2f6ffd3 changed the runner (F1); 90d7153e only adds the lease flags to main's new
  `rust/tests/format_vectors.rs` (+ main merge). rust/src, run_on_engine.py, rust_tests.txt, test_server_cli.py and
  cli.rs are identical between a2f6ffd3 and 90d7153e (git diff empty).
- **Codex:** no Codex verdict on #742 at any head. (Fable posted three "independent review" comments by other Claude
  sessions: HOLD f276ade1, APPROVE b746a151, HOLD a2f6ffd3 answered at 90d7153e.)
- **Verdict: APPROVE at `90d7153e`.** Duet's F1, F3 fixed; F2 fixed in substance (wording note below).

## Ran
- At 90d7153e: `SNC_REQUIRE_DIRECT=1 cargo test --release` all ok, 0 failed (cli 4, crash 2, format_vectors 6,
  lease_reuse 3, recovery 9, server 2, shard 14, u7 6, lib); faults tests 1+1; cross_engine --ignored 5/5;
  differential seeds 1-3, 1/1 each; run_on_engine CI mode: 2 pass, 51 not yet, 7 starts no server, exit 0;
  `--all` with an exit-1 fake engine on test_lease_blocks + test_listen_exposure: 10 fail (all rows).
- At a2f6ffd3 (same runner/server code): full `--all` on the real Rust server: 2 pass, 50 not yet, 7 starts no server,
  1 fail = test_snc_bench_cli, because my C++ build lacked `snc_bench` (FileNotFoundError); after building it, that row
  is "not yet". So --all is clean, and it needs a full C++ build (CI builds no snc_bench; CI never runs --all).
- F1: `--all` with a fake engine that exits 1, and one that hangs, on 15 rows (lease_blocks, system_objects,
  listen_exposure, s1): **every row fails** (at b746a151 the waiting ones were "not yet").
- F2: HEALTH/STATUS side by side (probe health_env.py, at b746a151): C++ 41 HEALTH keys, Rust 6; 35 missing; STATUS
  lacks only writes_waiting.
- F3: SNC_HA_KEEP=1 refused by name on Rust, starts on C++.
- Mutants (caught, restored): drop SNC_HA_KEEP from WAITING_ENV -> cli.rs `every_cxx_variable_is_refused_by_name`
  fails (b746a151 and a2f6ffd3); revert the bare-relative --data-dir fix -> test_server_cli.py fails on Rust; change
  the unknown-verb reply -> test_server_cli.py fails (a2f6ffd3).

## Notes (non-blocking)
- F2 wording: README says HEALTH lacks "the loop timing and checkpoint fields"; 19 of the 35 missing keys are admin-port
  counters (adm_q, adm_half, adm_kept_*, adm_write_*, ...), neither timing nor checkpoint. "ends at shards=" is exact.
- SNC_HA_KEEP=0 (C++'s off switch, tools/ha.h) is refused too, though C++ starts; fail-closed. Empty value starts on both.
- Runner: two rows accept "timed out after 60 seconds" and one "AssertionError: 4" as the expected text; a server that
  fails in a way printing those would read "not yet". My exit-1 and hang fakes did not. No automated test exercises
  `--all`, and CI does not run it, so staleness is caught only when someone runs it.
- Still open from Stage 0c review (unchanged): HEALTH + 10 KB junk resets on Rust vs close on C++.

## Not run
Power loss; clippy/fmt; the TLS/witness rows; a full `--all` at 90d7153e itself (code identical to a2f6ffd3).
Probes: /tmp/duet744/out/probes/health_env.py, fake_exit1_server.sh, fake_hang_server.sh.
