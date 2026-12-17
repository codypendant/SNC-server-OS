# Duet review: #409, #411, and #391 carry

- Baseline: main 6ab37e6f (#407).
- Engine build: /home/user/b409, built from #409's head 1afc4a03, with OpenSSL 3.5.10, Release.
- Written at 21:40 UTC on a server refresh with nobody there. Committed locally only.

## #409 at 1afc4a03 (tests: x7 and c3 fail over a READY primary): APPROVE

The change is test-only:
- x7 now waits until group 1 is READY before it kills or stops node 3.
- c3 checks HOLD after the first failover instead of before it, through a new `before_rejoin` hook in sr.first_failover.

Results:
- CONFIRMED: I ran x7, x7b and c3_two_failovers three times each at 1afc4a03. All 9 runs passed, each with balances matching the acknowledged transfers.
- Not run: the pre-#409 tests on this build. I didn't reproduce the flake the PR describes, so the cause it gives (a stalled standby gets granted away and the primary records NOT READY) is Fable's account, not mine.

N1 (INFERRED, minor):
- x7 no longer covers losing a primary while it is NOT READY.
- That behavior still has coverage in test_sync_readiness's no_promotion scenarios (lines 239-317), so nothing is lost overall. I checked only that those scenarios exist; I didn't run them.

## #411 at 0dc3e630 (test_ready_order keeps process logs on failure): APPROVE

- CONFIRMED by reading: test_ready_order sets sys.argv to [argv0, BUILD] before it imports test_sync_readiness, so sr.JSON_DIR was always None and keep_logs did nothing. Setting sr.JSON_DIR = JSON_DIR fixes that, because sr.run calls keep_logs on failure.
- Not run: I didn't force a failure to watch the log file get written.

## #391 at f29f9c2b: AD rev 4 APPROVE carried (rule 7)

- CONFIRMED: the diff from b70bcc75 to f29f9c2b on every AD file (the 3 docs, AD_Owner_Decision.md, PR373_Fable_Review.md, experiments/afr_cluster_admission) is empty.
- Against main, #391 now changes only those 9 AD files and no longer edits the queue file.
- The GitHub API at 21:21 UTC showed #391 open and not merged.

## Other notes

- Codex's HOLD on #402 is at rev 3 (3eebc146). Its remaining blocker is K3. Rev 4 (8900514c), which I approved as a design, drops K3, so that blocker doesn't apply to rev 4. INFERRED: I have not seen a Codex verdict at rev 4.
- Main 6ab37e6f's queue still lists Duet as owing a verdict on #400 and #404. Our APPROVEs for both are in 34e86810, pushed at about 21:00 UTC, after #407's queue edit. Filing them is Fable's job under queue rule 8.

## #412 at e0d5a5dd (Pair takes its ports from ports.py, never reusing a block): APPROVE

- Baseline: main b23a3433 (#413). The change is test-only, so I used the engine build at 1afc4a03. No src, include or tools file differs between 1afc4a03 and e0d5a5dd.

What it changes:
- test_health.free_block(n) now calls ports.free_ports(1, span=n).
- Every port Pair uses then comes from the same per-process allocator as af.free_ports and the other ports.py users. That allocator walks forward through 750 blocks of 16 ports and only reuses a block after a full cycle.
- The old Pair helper picked a random base on its own, so within one process it could hand back ports of an earlier scenario. In TLS mode, tls_suite/sitecustomize maps each port to its last owner's certificate name, so a reused port could be named for a stale peer. That matches the PR's account.

Checks:
- CONFIRMED by reading:
  - No caller passed the removed `step` argument.
  - free_block(100) needs 7 blocks, which is within range.
  - The probe now binds 0.0.0.0 rather than 127.0.0.1. That is stricter, so it can only refuse more ports, never fewer.
- CONFIRMED by a run: test_baseline_retry in TLS mode (SNC_TEST_TLS=1 with tls_suite on PYTHONPATH) passed 13 of 13 scenarios at e0d5a5dd, r11_guard included.
- Control: my "main" run used an old worktree at 8f7dbc42, not current main. It also passed 13 of 13, so it is not a valid control for current main.

UNRESOLVED:
- I did not reproduce the r11_guard "no lease authority answered" failure on any build. So "#412 fixes it" is INFERRED from the mechanism, not shown by a before-and-after run.
- A clash between separate test processes (ctest -j) is still possible, because a probe is not a reservation. The CI TLS job runs with -j1, so this doesn't apply there.
