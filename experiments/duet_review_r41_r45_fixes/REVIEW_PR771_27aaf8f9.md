# Duet review: PR #771 "Rust Stage 1: in-memory mode"

- Head reviewed: `27aaf8f97776446286502a9006a7f6496ed4980c` (rechecked at end). Requested head was `6aa012dd`; the head moved
  to a merge of #770's new head. The slice (`claude/rust-shards...claude/rust-in-memory`) is byte-identical between the two
  heads (diff of slice diffs: 0 lines); nothing under `rust/` changed. Runs at `6aa012dd`, with the differential, cross-engine
  and process runner rerun against a C++ build of the new head and the new head's tests/.
- Codex: no "Codex independent review" comment on #771 at either check.
- Verdict: **APPROVE** of this slice at `27aaf8f9`, merging only after #770 (whose F1 applies here too: a shard panic in
  memory leaves the server half alive).

## Attack and results
- In memory vs C++ without --data-dir, 2 shards, `--no-mint-local` (P7): 400 creates plus 200 near-creates, no ID twice,
  owners spread over both shards, each found through every port with the durable flag set, same delete refusals, restart
  empty (NOT_FOUND), startup line identical, no `space uuid` line. STATUS equal on every key Rust has (`min_copies=0
  achievable=none`, uuid all zero); C++ has more HEALTH/STATUS keys (pre-existing, "as far as they go").
- Command lines in memory, both engines start: `--data-dir ""`, `--space-uuid 4e...`, `--sb-placement unchecked`,
  `--group-commit-us 50`.
- Per-caller order and directory probes rerun with this binary: P9 0 differences in 3,000 answers; P3/P4 as in #770.
- Accounting read: in memory the delete's tombstone hold is released at once (`drop_tombstones` in `delete`), reads never
  wait; no admission leak found.

## Ran (counts)
- Rust suite: 137 passed, 0 failed, 19 ignored.
- Cross-engine 6/6 (old and new C++). Differential seeds 1, 2, 3, 7 at old C++ and 1, 2 at new C++: 5/5 each, including
  `in_memory_it_answers_as_the_cxx_engine` and `several_shards_answer_as_the_cxx_engine`.
- Process runner on Rust (new head's tests/): 7 pass (test_server_cli incl. c7, test_default_shards, test_lease_blocks
  t2, t3, t2b, t2b_dir, t6), 48 not yet. C++ `test_server_cli.py`: ok, incl. c7.
- Mutants (restored, worktree clean): M5 delete in memory not flagged durable: normal suite passes, differential
  `in_memory` fails at step 380. M6 STATUS `min_copies=1` in memory: test_server_cli fails. M4 every shard mints from
  one lease in memory: normal suite passes (137/137); differential `in_memory` hangs instead of failing (no read timeout;
  see #770 F1). Weak spot: no non-ignored test of in-memory IDs being unique across shards.

## Not run / inferred
- Overload in memory, SIGKILL under load in memory, clippy, performance.
