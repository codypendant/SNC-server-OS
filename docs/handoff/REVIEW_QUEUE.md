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
| #280 C++: history file with 65536 streams no longer hangs startup (AFR-R-37, Duet F8) | `00ceb04` | defect fix | Codex | waiting |
| #281 AFR-R-36: index lookups answer from undurable writes (evidence, docs; Duet F7) | `2741d3f` | evidence review | Codex | waiting |
| #282 AFR-R-36: bounded design for durable index lookups (PROPOSED, docs) | `1f2a025` | design review, then cody's decision | Codex | waiting |
| #286 AFR-R-40: clients can no longer delete system objects or find them by index (Duet F1, F2) | `a98fd5d` | defect fix | Codex | APPROVE by Codex and Duet at `84ce492`; later commits file the review and merge main |
| #293 AFR-R-44: sequenced requests with a short prefix or client_id 0 refused E_BAD_ARGS (Duet F5b) | `cee0ef8` | defect fix | Codex, Duet | waiting |
| #294 AFR-R-45: a refused `--standby` start no longer demotes a primary's directory (Duet F6) | `569353c` | defect fix | Codex, Duet | waiting |
| #296 AFR-R-42: a stray connect no longer drops the standby's replication link (Duet F4) | `38b2248` | defect fix | Codex, Duet | waiting |
| #297 C++: bound unread client output and answer half-closed clients (AFR-R-41, AFR-R-43; Duet F3, F5a) | `9c4e4e4` | defect fix | Codex, Duet | waiting |


## Recorded verdicts not tied to a queue row

| Subject | Commit | Reviewer | Verdict | Where |
|---|---|---|---|---|
| Space lineage after D1-D8 (`docs/AFR_SPACE_LINEAGE.md`) | `b0082ca` | Duet | FINDINGS L1-L3 | `investigations/duet/space-lineage-review` `72d304b` |
| Duet's three branches above | `b55548a`, `de13991`, `72d304b` | Codex | APPROVE #289, APPROVE #286, FINDINGS (L1 valid, L2 research only, L3 valid trust boundary) | comment on #291 |
