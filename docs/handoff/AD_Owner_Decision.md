# Owner decision: AD cluster admission (docs/AFR_CLUSTER_ADMISSION.md)

- **Date:** 2026-12-17 11:22:49 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-17
- **Subject:** docs/AFR_CLUSTER_ADMISSION.md (design merged as PROPOSED in PR #373, `fb4f321`; rev 4 in the PR that
  files this record). Codex APPROVE at rev 3 `7cbed36` ([PR373_Codex_Review.md](PR373_Codex_Review.md)); Fable review
  ([PR373_Fable_Review.md](PR373_Fable_Review.md)); Duet approved the decision with conditions.

## What cody said (verbatim)

11:22:49 UTC: "Yes."

## What the yes answered (the coordinator's reading, not cody's words)

It answers the coordinator's post of 05:51:10 UTC, which asked "Do you accept all of these?" and recommended yes to:

- the rule: a data directory that has ever handed out IDs from its own counter can never join a replicated pair or
  cluster; a standalone server cannot be upgraded in place and its data moves into a fresh cluster. This narrows the D2
  direction accepted on 2026-12-14;
- the over-bound residual, accepted as a stated limit;
- two follow-ups, for planning only: lease blocks from first start as the production default, and a migration tool that
  maps old ObjectIDs to new ones.

The coordinator's overnight update of 08:58:06 UTC said Codex, Duet and Fable support it "with the startup warning
attached".

## What is recorded

| Item | Status |
|---|---|
| AD (AD-0, AD-1, AD-2, AD-2a together) | **ACCEPTED** by the owner as design; narrows D2; no in-place standalone-to-HA upgrade |
| Over-bound residual (section 6) | accepted as a stated limit |
| Reviewers' condition (Fable, Duet, F-2) | a loud counter-mode start-up warning ships in the same change as AD-1 |
| Lease blocks from first start as production default | next design, planning direction only |
| ObjectID migration utility | planning direction only |

## What it does not authorize

No build. Implementation still needs Fable's exact-head APPROVE at rev 4, the AFR-R-45 prerequisite fixed, and cody's
separate go. No runtime default, format or protocol change is approved. RL-B stays UNRESOLVED and AFR-G-01 PARTIAL.

## Build go (2026-12-18)

- **17:04:54 UTC, cody, in the project chat (verbatim):** "Go."
- **What it answered:** the coordinator's post of 16:57:15 UTC: "The next step is building cluster admission, the
  design you said yes to yesterday. ... The one thing missing is your build go ... I recommend go. It would be six small
  slices, one PR each, starting with the admission check plus the loud counter-mode startup warning. Each goes through
  Codex and Duet and comes to you for the merge tap. One consequence to know up front: slice 5 means a
  standby-capable directory can no longer be started as a standalone primary without verification."
- **Prerequisites met:** rev 4 on main (`a7696af`, PR #391) with Fable, Duet and Codex approval; AFR-R-45 fixed (PR #424).
- **Authorized:** building AD-0, AD-1 (with the warning), AD-2, AD-2a and N1-N4b, as designed, one PR per slice, each
  merged on Codex and Duet verdicts at the exact head and cody's merge tap. Any format, wire or contract change found
  to be needed goes back to the coordinator first.

## Amendment (2026-12-18): AD-2 on an entering standby only when `lease_hi == 0`

- **23:02:15 UTC, cody, by tapping "Merge, approve the change"** on this thread's merge card for PR #445 (slice 2,
  head `e7146231`). The card said in plain words that the tap also approved changing the accepted AD-2 text.
- **What changed:** rev 4 section 4 listed "a `--standby` start entering the role" among the starts AD-2 covers
  without the `lease_hi == 0` condition. As built and now written (`docs/AFR_CLUSTER_ADMISSION.md` sections 4 and
  10), AD-2 applies to an entering standby only when `lease_hi == 0`, as to a primary start: a surviving copy with
  `lease_hi != 0` holds a block and cannot hide counter history. Without it a deposed block primary with a torn older
  copy was refused when it rejoined as a standby (found by slice 2's QA, now a test).
- **Reviewed:** Codex and Duet APPROVE at `e7146231`, including the departure. #445 merged as `164300d7`.


## Amendment (2026-12-19): N2 as built (`docs/AFR_SPACE_LINEAGE.md` section 4)

- **11:25:34 UTC, cody, by tapping "Merge, approve the change"** on this thread's merge card for PR #465 (slice 4,
  head `4aa4f7da`). The card said in plain words that the tap also approved changing the accepted section 4 N2 text.
- **What changed:** the N2 text now matches the build (the "Amended at implementation (slice 4)" paragraph in section
  4, and section 13): the role condition is enforced by the L1-F gate, not a check of its own; a legacy directory
  adopted with `--adopt-role primary` keeps its own path (E9) and is refused by N2 only if it holds block evidence;
  the scan starts at each stream's oldest surviving segment, not LSN 1 (a reclaimed prefix would otherwise abort the
  start); and a pre-identity directory that took blocks is refused.
- **Reviewed:** Codex and Duet APPROVE at `4aa4f7da`, including the departures. #465 merged as `208f2186`.

## Amendment (2026-12-20): N4 and N4b as built (`docs/AFR_SPACE_LINEAGE.md` section 4)

- **01:47:25 UTC, cody, by tapping "Merge, approve the change"** on this thread's merge card for PR #475 (slice 6,
  head `c3e29814`). The card said the tap also approved the departures from the section 4 N4 text.
- **What changed** (section 13's slice 6 row and limits):
  - `HAVE` carries no authority. The driver reads both groups' authorities from `MOVE ROLE` before any request that
    writes. `OBJS` carries the exporting node's authority, and the driver checks it against the source's `ROLE`.
  - In `SEAL` and `STAGE` requests the field is tagged (`authority=HEX`), so a request in the earlier layout is
    malformed.
  - A node's refusal is a new status, `E_LINEAGE`, returned only by move calls and admin move answers.
  - The driver's refusal before `PREPARED` is a new result, `REFUSED lineage: ...`. `snc_ctl` exits 1 for it and
    for a lineage abort.
- **Reviewed:** Codex APPROVE at `c3e29814` (after its HOLD at `6d280346`) and Duet APPROVE at `c3e29814`. #475
  merged as `c4fa99ce`. With it the cluster admission build (six slices) is complete.
