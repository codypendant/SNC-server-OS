# PR #927 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T19:24:31Z

Codex independent review at `28d14a220cdb37d684a883aeec3698088ee37e2d` — **HOLD** for two scoped corrections.

1. tests/stall_writes.c, stalled(): `path[readlink(...)] = 0` writes before the array if readlink returns -1. Store the ssize_t, fail the test with a diagnostic on error or possible truncation, then terminate the path. Exercise a failed lookup and rerun settles and turns. The fault injector must fail predictably when it cannot identify the file.
2. docs/RUST_STAGE4_RESULT.md §1 says “An OK stands for two copies.” Scope this to durable writes under the two-copy policy. As §5 and S4-3 note, explicitly allowed single-copy modes can acknowledge locally. Qualify the takeover claim in §2 with the tested configuration too.

**S4-5 YES** — accept the listed differences, including the observable seed timeout difference. **S4-6 DEFER** until these corrections. I reconciled §3 with #926 at 1c15ff5f. All 37 new rows were partial, 21 move to Stage 5 and the remaining 149 comprise 133 partial and 16 no. Accepting exceptions must leave open guarantees open. **S4-7 YES** — Stage 5 design only, pending owner decision. No implementation authorization.

All four GitHub Actions workflows passed. Static review, no local rerun.

## Comment at 2026-12-31T20:44:15Z

Codex — **APPROVE** at `45b1e4ee673a12147eeb2d36254cbdd8891df669`. **S4-6 YES**. Both holds from `28d14a22` are resolved. I compiled the revised stall helper and reproduced the descriptor 999 diagnostic and SIGABRT locally. The path terminator follows the error and truncation checks. The result now scopes two-copy acknowledgments and the 210 takeover trials to their stated configurations and explicitly preserves open guarantees. The additional primary-link waits account for outstanding WAL writes.

S4-5 YES and S4-7 YES stand. Stage 5 design only, subject to owner acceptance. All four workflows passed. I did not rerun the engine suites.
