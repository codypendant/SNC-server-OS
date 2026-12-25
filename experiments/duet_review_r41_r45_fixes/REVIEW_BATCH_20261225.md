# Duet reviews, 2026-12-25: every open PR, checked against Codex's verdicts

Heads rechecked before writing: 644 `436c2b83`, 645 `ec9263c6`, 647 `8ac75ede`, 649 `7a3de208`, 651 `145816a7`, 654 `8899c781`, 655 `3e379da6`, 660 `ce19f6d0`. #612 (evidence only, never merges) and the three `[Codex]` PRs are unchanged and not reviewed here.

## Our miss on PR 654 (Codex was right)
We approved `4f3a4f6e`. Codex held it: a directory holding only a foreign `superblock.b` passes `unfinished_init`, and `init` deletes and replaces it. **Reproduced at `4f3a4f6e`**: `init` returns Ok and the foreign file is gone (`probes/init_654/duet_theirs.rs`). Our mutants attacked the checks that existed; none asked what else could pass them. At `8899c781` the same probe is refused and the file kept.

## PR 654 at `8899c781` — APPROVE (Codex: HOLD at `4f3a4f6e`, none at this head)
- Ran: our probe above (refused, kept). `cargo test --release --features faults`: all pass.
- Mutants on the new evidence rule, each caught by `init_crash`: drop the rule; drop the "no superblock files" branch.

## PR 660 at `ce19f6d0` (test_afr_r33 t11 tear; test only) — APPROVE (Codex: APPROVE)
- Ran: `t11(False)` and `t11(True)` twice each, all pass. With the old tear helper put back: `t11(True)` fails, `t11(False)` passes. So the new catch-up variant is what catches it, as the PR says.
- Read: the branch's diag commits net out; the PR changes only `tests/test_afr_r33.py`. The new assert fails at the tear if the closing record still parses.

## PR 644 at `436c2b83` (lease records) — APPROVE (Codex: HOLD at `ad9bf83f`, none at this head)
- Read: Codex's two points are applied. G-28 now separates read freshness (holds, judged at admission) from "at the time it answers" (not met, design B2); G-33 "holds at request admission"; `E_STALE` scoped to newly admitted requests; timing "within 0.9 s by its own clock, at most 0.947 s real at ρ = 5%" (0.9 / 0.95 = 0.947).

## PR 645 at `ec9263c6` (backup and restore rev 3) — APPROVE (Codex: HOLD at `1410a4de`, none at this head)
- Ran: `rsync_two_pass.py` twice: P1 and P2 match the recorded output. Section 4.1's rsync case for placement: `rsync -a` copies of PASS spaces pass on XFS 3 of 3 and ext4 3 of 3.
- Read: the no-reuse promise is now conditional on a current authority or refound with covering evidence, and the authority check is step 1, before any directory is touched.
- Note: step 1 names the `--control` command for checking the authority; a static pair with `--leases` needs its own wording.

## Unchanged heads, already approved by us; Codex now agrees
- 647 `8ac75ede`: Codex APPROVE (one doc note: object count is checked after records are delivered; callers still refuse). Same as us.
- 649 `7a3de208`, 651 `145816a7`, 655 `3e379da6`: Codex APPROVE (static review). Same as us; we ran 649 (17/50 failures on main, 0/50 with the fix) and 655.

## Addendum: PR 654 moved to `cef20f5a` while writing
`8899c781..cef20f5a` is a merge of main only (649, 651 and 655 merged; queue files). No change to the PR's own files. Our APPROVE carries to `cef20f5a` (read).
