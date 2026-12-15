# Review queue

Three agents work on this repo: **Claude** (Claude Code; the only agent that pushes to `main`),
**Codex** (the OpenAI GPT reviewer; "Codex" in these docs) and **Duet** (Claude Duet, outside
adversarial reviewer). cody decides architecture; everything else flows through this file.

## Protocol

1. Claude lists every item that waits on a review below and keeps the table current.
2. A reviewer posts the verdict as a PR review or PR comment, or as a file on the reviewer's own
   branch `investigations/<agent>/<topic>` (`codex` or `duet`), optionally with a draft PR titled
   `[Codex]` or `[Duet]`. Duet's earlier `claude/investigation-*` branches also count.
3. Every verdict names the **exact commit reviewed** (full or 7+ char SHA), the verdict
   (APPROVE / HOLD / FINDINGS) and any required actions. A verdict without a commit is not recorded.
4. Reviewers never push to `main` or to Claude's PR branches.
5. Claude records verdicts in `docs/handoff/` as before. A reviewer's approval lets Claude merge a
   docs PR or a plain defect fix once CI is green. Anything touching a contract, a wire or on-disk
   format, or the architecture still needs cody's explicit yes; a reviewer recommendation alone
   records nothing.
6. A new commit on a PR resets its review: the verdict must name the new head.

## Awaiting review

| Item | Head | Review asked | For | Status |
|---|---|---|---|---|
| #280 C++: history file with 65536 streams no longer hangs startup (AFR-R-37, Duet F8) | `838d22b` | defect fix | Codex | Codex APPROVE at `00ceb04`; head moved (rebase), Codex asked to revalidate the new head before integrating |
| #281 AFR-R-36: index lookups answer from undurable writes (evidence, docs; Duet F7) | `f4d368d` | evidence review | Codex | Codex APPROVE at `2741d3f` (evidence/docs); head moved (rebase) |
| #282 AFR-R-36: bounded design for durable index lookups (PROPOSED, docs) | `8c4a3cf` | design review, then cody's decision | Codex | Codex APPROVE at `1f2a025` as PROPOSED design only, implementation NOT authorized (D1-D7 need cody); merge after #281 |
| #294 AFR-R-45: a refused `--standby` start no longer demotes a primary's directory (Duet F6) | `35535e2` | defect fix | Codex, Duet | Codex APPROVE at `35535e2` (document snc-b2 identity-gate failure as baseline first); Duet APPROVE at `569353c` (src/tests identical at `35535e2`) |
| #296 AFR-R-42: a stray connect no longer drops the standby's replication link (Duet F4) | `cd9b73b` | defect fix | Codex, Duet | Codex APPROVE at `cd9b73b` (same-source-IP limit recorded); Duet APPROVE at `38b2248` only, waiting on Duet at `cd9b73b` |
| #297 C++: bound unread client output and answer half-closed clients (AFR-R-41, AFR-R-43; Duet F3, F5a) | `f63f7db` | defect fix | Codex, Duet | Codex APPROVE at `f63f7db` (conditional on Duet re-review; Q1's cap removed; no global connection quota or idle deadline yet); Duet FINDINGS Q1 at `9c4e4e4`, waiting on Duet re-review |
| #299 AFR-R-40 follow-ups: S2/S5 regressions, AFR-G-65 reserved-object invariant, `OpCtx::local` and `Registry::add_op` refuse reserved types (code, tests, register) | `7e0102c` | defect fix | Codex, Duet | Codex APPROVE at `7e0102c`; waiting on Duet |


## Recorded verdicts not tied to a queue row

| Subject | Commit | Reviewer | Verdict | Where |
|---|---|---|---|---|
| Space lineage after D1-D8 (`docs/AFR_SPACE_LINEAGE.md`) | `b0082ca` | Duet | FINDINGS L1-L3 | `investigations/duet/space-lineage-review` `72d304b` |
| Duet's three branches above | `b55548a`, `de13991`, `72d304b` | Codex | APPROVE #289, APPROVE #286, FINDINGS (L1 valid, L2 research only, L3 valid trust boundary) | comment on #291 |
| AFR-R-41 to R-45 fixes (#293, #294, #296, #297) | `cee0ef8`, `569353c`, `38b2248`, `9c4e4e4` | Duet | APPROVE x3, FINDINGS Q1 on #297 | `investigations/duet/review-r41-r45-fixes` `532cd0c` |
