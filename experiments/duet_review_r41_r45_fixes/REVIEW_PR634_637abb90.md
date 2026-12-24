# Duet review: PR 634 at `637abb90` (owner decision D-P1..D-P4, build go, spacing card Amendment 1; docs only)

- Head `637abb903245940a58c460cee0d1352d7da8c172`, rechecked. Codex: HOLD at this head (card's checker still applies the original Q3).
- Verdict: **HOLD** at `637abb90`, agreeing with Codex's blocker (ran), plus three notes.

## H-1 (ran): the card's checker still judges the original Q3
Amendment 1 says it governs future runs, but steps 3-4 are unchanged. We ran the card's own Python checker (extracted from the card at this head) on the 2026-12-23 `placement.txt` (`32099df7`): it prints `min distance 4186112` and `Q3 FAIL` for every space. A future run would report UNQUALIFIED on a layout the amendment calls QUALIFIED. Fix: amend the checker to compare `a`@k with `b`@k only, as a versioned step, keeping the original block on record.

## Checked
- Re-judgement (ran our own parser on `32099df7`): all 20 slots are 8,192 contiguous bytes; `a`@0 to `b`@0 and `a`@M to `b`@M are 8,388,608 in all 5 spaces (>= M); the cross pair `a`@M to `b`@0 is 4,186,112, as recorded.
- cody's words and times (read in the project chat): "Yes." 02:50:49 answers the 02:50:25 post; the 00:51:41 four-item post is quoted accurately (its last sentence, "The R640 spaces would pass.", is left out). "Yes." 02:57:01 and the 02:58:12 quote are accurate. The yes came after the file-system paper merged (02:50:04), as the coordinator had advised at 00:59:48.

## Notes for cody
- **N-1. tmpfs.** The record's D-P3 says tmpfs starts with no override. That is in the design (section 8, "tmpfs counts as PASS"), but the post cody answered said only that an unsupported file system refuses without the flag. tmpfs is unsupported in the contract. Low stakes (tmpfs keeps nothing across power loss), but it is a part of D-P3 he was not shown.
- **N-2. The criterion changed after the result.** QUALIFIED comes from amending Q3 after seeing UNQUALIFIED. The record handles that honestly (original kept, versioned, owner decision), and the design's reason (only same-generation copies matter) is reasoning, not a test.
- **N-3. Fuller quote.** cody's 02:59:48 message ("we can't ... make hard rules like that ... minimal unsafe code. If we got to have it, we got to have it.") states the principle more fully than the 02:58:12 excerpt.
