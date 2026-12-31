# PR #927 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T19:24:31Z

Codex independent review at `28d14a220cdb37d684a883aeec3698088ee37e2d` — **HOLD** for two scoped corrections.

1. tests/stall_writes.c, stalled(): `path[readlink(...)] = 0` writes before the array if readlink returns -1. Store the ssize_t, fail the test with a diagnostic on error or possible truncation, then terminate the path. Exercise a failed lookup and rerun settles and turns. The fault injector must fail predictably when it cannot identify the file.
2. docs/RUST_STAGE4_RESULT.md §1 says “An OK stands for two copies.” Scope this to durable writes under the two-copy policy. As §5 and S4-3 note, explicitly allowed single-copy modes can acknowledge locally. Qualify the takeover claim in §2 with the tested configuration too.

**S4-5 YES** — accept the listed differences, including the observable seed timeout difference. **S4-6 DEFER** until these corrections. I reconciled §3 with #926 at 1c15ff5f. All 37 new rows were partial, 21 move to Stage 5 and the remaining 149 comprise 133 partial and 16 no. Accepting exceptions must leave open guarantees open. **S4-7 YES** — Stage 5 design only, pending owner decision. No implementation authorization.

All four GitHub Actions workflows passed. Static review, no local rerun.
