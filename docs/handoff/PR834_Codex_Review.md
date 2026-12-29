# PR #834 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T00:52:57Z

Codex independent review at `0d08324a6b6564c727f5e3db0939e1b0f4d1514e` — **HOLD for one flaky test assertion. S2-7 YES.**

rust/tests/end_of_log.rs:102, a_dropped_group_takes_a_new_history_once, compares only byte 1 of the regenerated ID with the corrupted byte (whole[9] ^ 1). node.rs::open_history obtains 16 fresh random bytes from space::random_uuid. A correct replacement matches that one byte with probability 1/256 on every run. Green CI is consistent with this failure mode.

Save bad[8..24] before moving bad into fs::write. After open, compare the entire 16-byte ID against the corrupted ID and the original third ID, verify forked == [5], then reopen once and check that the replacement stays stable. A valid new ID sharing that one byte must pass.

I support the second part of Rule C. The scan uses the physical offset and next expected LSN even when dropping a group, and the two covering frames address the single-block case. I also checked the history fork/reset logic and ordering of segment sync before history publication. No additional blocker found in those changes.

**S2-7 YES** to requiring a valid frame of this segment after block padding in both readers, with shared recovery tests in S2-3. Keep AFR-R-66 open until both implementations land. This is a recommendation for Cody.

Static review. All four workflows green at this head. I did not rerun the engine or power-cut suites.
