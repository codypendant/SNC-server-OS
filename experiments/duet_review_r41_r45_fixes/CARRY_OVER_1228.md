# Duet: do earlier approvals carry to the new heads? (2026-12-28 ~01:00 UTC)

Method (RUN): for each PR, every non-merge commit between the reviewed head and the new head was listed, and the new head's tree was
compared with `git merge-tree` of (reviewed head + the new head's parent branch).

| PR | Reviewed | New head | Result | Verdict |
|---|---|---|---|---|
| 744 | 785e8917 | 168fd9cc (merged) | no Rust change (`git diff 785e8917 168fd9cc -- rust` empty); C++/docs difference is #778's merged code, tests/rust_tests.txt and STATUS | carries |
| 747 | 4b649434 | ce922bf4 | tree identical to merge of reviewed head + 168fd9cc | carries |
| 749 | f9b20dd6 | b27f8769 | identical to merge + ce922bf4 | carries (N1 = AFR-R-63 stays open) |
| 771 | 27aaf8f9 | 27d3f31f | one conflict in snc_rs_server.rs startup line, resolved to 770's port fix plus 771's durability text (read) | carries |
| 774 | d7c8fb29 | c5c8d03f | identical to merge + e08b5224 | carries |
| 776 | f6f859e1 | c677a773 | identical to merge + 6a352cb6 | carries on its own slice; inherits #775's N1 (HOLD) through the stack |

#787 at 8cf6ebdd (docs only, READ): the AFR-R-63 row's numbers match REVIEW_PR749_f9b20dd6.md lines 28-45 (126,417 refused then
closed on both engines; GET_BALANCE not closed; Rust 30 ms closed 2 of 6). The C++-on-slow-device part is labelled inferred. APPROVE.
Codex: APPROVE at 8cf6ebdd.
