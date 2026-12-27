# Owner decision: AFR-R-60 returned standby of an older term, ST-1 to ST-3

- **Date:** 2026-12-27 13:11:05 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-27
- **Subject:** `docs/AFR_STANDBY_TERM.md` section 8, PR #734 at head `68c3452a`, approved there by Codex (comment
  8121094132) and Duet (`d7768947`)

## What cody said (verbatim)

13:11:05 UTC: "Yes."

## What the yes answered

The coordinator's table of 13:10:42 UTC, with yes to ST-1, ST-2 and ST-3 and "not yet" to ST-4 from Claude, Codex
("defer") and Duet. Its text said: "A yes sets the direction and authorizes no engine code. ST-3 authorizes one docs PR,
after one more test run of the case where the primary is on a conflict hold. The build go comes back to you separately
once the two-copy rule (721) is merged." It ended: "I recommend yes to ST-1, ST-2 and ST-3."

## What is recorded

| Item | Status |
|---|---|
| ST-1: AFR-R-60 is a defect, not a known limit | ACCEPTED |
| ST-2: a returning node makes the new primary's term durable before it answers, and neither nodes nor witnesses go past the highest valid term | ACCEPTED as design direction; no code |
| ST-3: correct the operator runbook in one small docs PR, after the conflict-hold case is run above term 0 | Authorized |
| ST-4: build the fix | **Not decided** by this yes. Given later the same day: `docs/handoff/AFR_R60_Build_Go.md` |
