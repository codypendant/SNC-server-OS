# Owner decision: superblock slot placement (AFR-D-02, D-P1 to D-P4 and the build go)

- **Date:** 2026-12-24 02:50:49 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-24
- **Subject:** `docs/AFR_D02_SB_PLACEMENT_DESIGN.md` (merged as PROPOSED in #623, 4daac584), section 8

## What cody said (verbatim)

02:50:49 UTC: "Yes."

## What the yes answered (the coordinator's posts, not cody's words)

cody replied to the coordinator's 02:50:25 UTC post, which asked: "does your yes also cover the four placement
decisions from earlier, which is the go to build the superblock spacing check in both engines? I recommend yes there
too."

The coordinator's earlier post, from 00:51:41 UTC, listed the four decisions. It recommended yes to all four, and said
"yes to all four is also the go to build the check in both engines, each PR still needing Codex, Duet and your tap":

1. "The spacing rule becomes 'the two copies of each superblock version sit at least the minimum distance apart',
   instead of all four copies from each other."
2. "Re-judge today's R640 evidence under that rule as a separate, versioned amendment, with no new run. It would pass
   at 8 MiB. The original unqualified verdict stays on record."
3. "Where placement can't be checked (an unsupported filesystem), the node refuses to start unless an explicit
   override flag is given. The override is never allowed in qualified runs."
4. "A failed check refuses every start, existing spaces included. The remedy is a reseed or fresh init."

## What is recorded (coordinator's reading, passed to this thread)

| Item | Status |
|---|---|
| D-P1: requirement P (each generation's two copies at least `M` apart; each slot one contiguous device range) replaces "every two slots" | **accepted** |
| D-P2: card Q3 amended to P as a versioned amendment; the 2026-12-23 evidence re-judged with no new run; the original UNQUALIFIED kept | **accepted**; see `docs/r640/D02_SB_SPACING.md` Amendment 1 and `docs/r640/D02_SB_SPACING_RESULT.md` Amendment 1. The criterion changed after the result was known; its reason is design reasoning, not a test |
| D-P3: UNCHECKED refuses unless `--sb-placement unchecked` is given; the override is never allowed in a qualified run | **accepted** |
| D-P3, tmpfs: on tmpfs the check passes with the label "no device-placement evidence", and tmpfs is refused for any qualified run. The 02:50:49 yes did not cover this (Duet, PR 634 note N-1), so the coordinator asked separately; see below | **accepted** 04:15:36 UTC |
| D-P4: FAIL refuses every start, existing spaces included. This means an existing node whose placement fails will not start after the upgrade; the remedy is a re-seed or a fresh init | **accepted** |
| Build of the check (design section 4, option B) in both engines | **authorized**. Each PR needs Codex and Duet at the exact head and cody's merge tap |
| R640 run | **not authorized** by this decision |

**tmpfs.** The coordinator asked at 04:15:06 UTC (its post, not cody's words): "So the question is only what the new
spacing check should do when a test lands on tmpfs, where there's no disk to check. I recommend it passes there with a
plain "no device evidence" label and is refused for any qualified run. Good with that?" cody, 04:15:36 UTC,
verbatim: "Yeah, I'm good with that." The engine has no notion of a qualified run. So the refusal sits with the run
cards: a qualified run's data directory must not be on tmpfs, and its log must show `superblock placement PASS`.

Review notes carried into the build:
- **Codex:** the UNCHECKED override never runs in qualified runs. tmpfs is labelled as having no device-placement
  evidence. A sparse `ftruncate` fallback whose slots are unmapped fails P. B11 is verified before and after extent
  conversion on ext4 and XFS. Real `FIEMAP` I/O errors are fatal.
- **Duet:** say plainly that FAIL means an existing node will not start after the upgrade.

## Rust: the Linux calls the check needs

The Rust engine needs `statfs`, `fallocate` and the `FIEMAP` ioctl, which std does not offer. cody answered "Yes."
(02:57:01 UTC) to the coordinator's question about putting them in one small module (`rust/src/sys.rs`). Then he
set out the principle that applies. From his 02:58:12 UTC message (an excerpt): "We never had a rule of no unsafe
code and no outside libraries. We just said we were going to have minimal unsafe code and external libraries.
Minimal required. If we can get by with none, yes, we're going to. But that was not a hard rule." His 02:59:48 UTC
message, in full: "We're in R&D right now, so we can't, it's not really, I don't think we're at the stage where we
can really just make hard rules like that. You know what I'm saying? We're still researching. Like, we're still
trying to find the best solution with the least amount of code. You know what I mean? But yeah, as far as unsafe
code, that was determined that we were going to have minimal unsafe code. If we got to have it, we got to have it."

So `sys.rs` is the minimal unsafe code this check requires, not an exception to any rule. The placement PR states each
unsafe call's safety argument and rewords the docs that had called "std only, no `unsafe`" a rule.

## Amendment 1: existing XFS spaces (2026-12-24 05:31:04 UTC)

Duet's review of PR 640 found, and the thread reproduced, that all six tested XFS spaces made by the earlier init
fail the check (their slot-0 copies are 8 KiB or 40 KiB apart), while ext4 spaces pass. Actual placement decides for
each space. Under D-P4 a node whose space fails refuses to start after the upgrade until it is re-seeded or
re-initialized. The 02:50:49 decision post did not say this.

The coordinator asked (05:30:04 UTC, its words, not cody's): "I still recommend keeping that decision. Those XFS
spaces never had the protection, we have no data on XFS that matters, and refusing is the honest behaviour. But
it's your call now that the cost is visible. Keep it as decided?"

cody, 05:31:04 UTC, verbatim: "Yeah, I'm going with your recommendation on the XFS situation."

D-P4 stands as decided. The evidence is in `docs/AFR_D02_SB_PLACEMENT_DESIGN.md` section 5.
