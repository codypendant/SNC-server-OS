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
