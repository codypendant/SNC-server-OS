# Owner decision: AFR-R-59 emptied primary, ED-1 to ED-7

- **Date:** 2026-12-27 12:50:25 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-27
- **Subject:** docs/AFR_EMPTY_PRIMARY.md section 0, PR #732 at head `e999bda8`, approved there by Codex
  (comment 8120620493) and Duet (`a5ce02fd`)

## What cody said (verbatim)

12:50:25 UTC: "Yes."

## What the yes answered

The coordinator's table of ED-1 to ED-6, with the same recommendation from Claude, Codex and Duet on each. The table's
text said: "A yes to all is the go to build it. That is one C++ PR with tests, the runbook and the register row,
reviewed by both before your merge tap. Nothing changes in the wire protocol, the disk format, flags or the Rust
engine, and no R640 run is involved."

It also said that a write acknowledged before the witnesses first record a new group's primary "gets tested in the
build and comes back to you if it is real".

## What is recorded

| Item | Status |
|---|---|
| ED-1: AFR-R-59 is a defect against AFR-G-13 | ACCEPTED |
| ED-2: under `--control` and `--witness`, an empty directory starts as primary only if a witness majority has no primary on record for the group | ACCEPTED |
| ED-3: exit status 12 for the refusal, with the order of the statuses documented | ACCEPTED |
| ED-4: runbook entry and the correction of step 4 | ACCEPTED |
| ED-5: groups without witnesses | DEFERRED; stays open in the register |
| ED-6: build, one C++ PR | Authorized; it needs Codex and Duet at its exact head and cody's merge tap |

Not covered by this yes: holding a new group's first acknowledgement until the witnesses have recorded its primary
(ED-7 in the design).

## ED-7, 2026-12-27 22:33:17 UTC

cody chose "Build ED-7" on the decision card "Build ED-7, so a new group's first writes can't be forgotten?" in this
work's thread. The option said: "A new group's primary gives no OK until most witnesses have recorded it. First writes
wait for that. One C++ PR, reviewed by Codex and Duet, then your merge tap." Codex and Duet had both recommended yes in
their reviews of PR #737 (comment 8121636652, `01b0ec4c`).

| Item | Status |
|---|---|
| ED-7: a new group's primary acknowledges nothing until a witness majority has recorded it | ACCEPTED; build authorized as its own PR, which needs Codex and Duet at its exact head and cody's merge tap |
