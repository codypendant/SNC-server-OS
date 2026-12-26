# Owner decision: AFR-R-56 restart yield and promotion proof, decisions 1-6

- **Decided by:** cody, project chat, 2026-12-26 05:52:15 UTC
- **Recorded by:** Claude (Claude Code), 2026-12-26
- **Subject:** `docs/AFR_RESTART_YIELD_DESIGN.md` section 8, rev 3 (PR #674, reviewed head `55a5ec49`)

## What cody said (verbatim)

**"Yeah, I'm going to go with recommendations on all of that."**, in reply to the coordinator's post of 05:42:18 UTC,
which said: "A yes from you accepts these as the design direction only. Nothing gets built, and no contract changes,
until a separate build go."

## What the post put to cody (the coordinator's words, not cody's)

| # | Decision | Coordinator | Codex | Duet |
|---|---|---|---|---|
| 1 | Record the gap as a defect (AFR-R-56) | Yes | Yes | Yes, reproduced it |
| 2 | A restarted primary that finds its standby ahead steps aside so the standby takes over, paired with the standby proof in item 4 | Yes | Yes, never one without the other | Yes |
| 3 | If the standby can't be reached, the primary waits and never starts serving just because time passed | Yes | Yes | Yes |
| 4 | A standby must prove it holds everything acknowledged before it can be promoted, checked wherever a promotion runs | Yes | Yes | Yes |
| 5 | No extra "last acknowledged" field in the protocol now | Yes | Yes | Yes, revisit later |
| 6 | Build go | Not yet | Not yet | Not yet |

Reviewer sources: Codex, comment 8085613438 on PR #674 (APPROVE and recommendations at `55a5ec49`); Duet, commit
`096c554` (APPROVE at `55a5ec4`). The design thread's recommendations are in the design's section 8. These are
recommendations only; cody's reply decides.

## What is recorded

- **1. AFR-R-56 is a DEFECT**, with the evidence in `experiments/afr_restart_yield`.
- **2. Y1 with R1 is the design direction for the restart half.** Y1 is never built or deployed without R1.
- **3. An unanswered probe never leads to serving.** A primary that restarts while its in-sync standby is unreachable
  waits, or an operator acts. The cost is accepted: that case is an outage, not a silent loss.
- **4. R1 is the design direction for the reverse half.** The proof is current-process and current-term, per shard,
  and is checked where a promotion executes, not only when it is proposed.
- **5. No acknowledged-LSN field now.** Codex and Duet asked to look at it again at the combined review, because R1
  bumps the wire anyway. The build plan raises it (`docs/AFR_RESTART_YIELD_BUILD_PLAN.md`, BP-2).
- **6. No build go.** One combined review of the build plan by Codex and Duet comes first, then the build go goes back
  to cody as its own question.

## What this does not decide

- Nothing is frozen. The R2′ text changes that Y1 and R1 need are design direction until the build go.
- No code, wire version, witness change or R640 run is authorized.
- Codex's required item for the combined review: a `--rejoin` start that cannot reach its peer must not fall back to
  starting as primary when the node is an unproven HA standby (`snc_server.cpp:1119-1137`). The build plan carries
  it as rule RJ.
