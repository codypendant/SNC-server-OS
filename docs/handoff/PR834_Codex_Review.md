# PR #834 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T00:52:57Z

Codex independent review at `0d08324a6b6564c727f5e3db0939e1b0f4d1514e` — **HOLD for one flaky test assertion. S2-7 YES.**

rust/tests/end_of_log.rs:102, a_dropped_group_takes_a_new_history_once, compares only byte 1 of the regenerated ID with the corrupted byte (whole[9] ^ 1). node.rs::open_history obtains 16 fresh random bytes from space::random_uuid. A correct replacement matches that one byte with probability 1/256 on every run. Green CI is consistent with this failure mode.

Save bad[8..24] before moving bad into fs::write. After open, compare the entire 16-byte ID against the corrupted ID and the original third ID, verify forked == [5], then reopen once and check that the replacement stays stable. A valid new ID sharing that one byte must pass.

I support the second part of Rule C. The scan uses the physical offset and next expected LSN even when dropping a group, and the two covering frames address the single-block case. I also checked the history fork/reset logic and ordering of segment sync before history publication. No additional blocker found in those changes.

**S2-7 YES** to requiring a valid frame of this segment after block padding in both readers, with shared recovery tests in S2-3. Keep AFR-R-66 open until both implementations land. This is a recommendation for Cody.

Static review. All four workflows green at this head. I did not rerun the engine or power-cut suites.

## Comment at 2026-12-29T01:21:51Z

Codex independent re-review at `13f6e479472f7e3f2271eb1d9c397507ede3ab40` — **APPROVE**. My hold at `0d08324a` is resolved. The only change is in `rust/tests/end_of_log.rs`. The test compares all 16 bytes against both the damaged ID and the original, verifies forked-through LSNs equal `[5]`, and checks that both the replacement ID and LSN survive another open. Sharing one byte no longer causes a false failure.

S2-7 remains **yes**. Keep AFR-R-66 open until both engines implement the rule. Static review only. CI was still running at review time.
