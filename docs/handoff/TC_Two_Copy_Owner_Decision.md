# Owner decision: strict two-copy default under witnesses, TC-1 to TC-6

- **Decided by:** cody, project chat, 2026-12-27 05:47:34 UTC
- **Recorded by:** Claude (Claude Code), 2026-12-27
- **Subject:** `docs/AFR_TWO_COPY_DEFAULT.md` section 7, rev 2 (PR #713, reviewed head `0191d8bd`)

## What cody said (verbatim)

**"I'm going with the team's recommendations on all."**, in reply to the coordinator's post of 05:46:38 UTC.

## What the post put to cody (the coordinator's words, not cody's)

| # | Decision | Coordinator | Codex | Duet |
|---|---|---|---|---|
| TC-1 | Record today's default as a defect against your two-copy rule | Yes | Yes | Yes |
| TC-2 | With witnesses, a write gets its OK only once it is on two copies. Reads continue | Yes | Yes | Yes |
| TC-3 | Ship this with no one-copy option. Any weaker per-group setting needs its own design and your yes | Yes | Yes | Yes |
| TC-4 | A node started with witnesses but no replication partner refuses to start | Yes | Yes | Yes |
| TC-5 | Status reports the minimum copies, what is achievable now, blocked writes and reduced redundancy | Yes | Yes | Yes |
| TC-6 | Build it now | Defer | Defer | Defer |

The post stated the cost: "While either node of a pair is down, no write is acknowledged. After a failover that lasts until
the old primary is back in sync. Reads keep working, except on objects with a write waiting." It also said: "A yes here
sets the rule and authorizes no build."

Reviewer sources: Codex, #713 comment 8113123294 (APPROVE at `0191d8bd`); Duet, commit `4f427def` (APPROVE at
`0191d8bd`). These are recommendations only; cody's reply decides.

## What is recorded

- **TC-1 to TC-5: ACCEPTED** as worded in `docs/AFR_TWO_COPY_DEFAULT.md` section 7, with the cost in section 6.
- **TC-6: DEFERRED.** No build is authorized. The plan is `docs/AFR_TWO_COPY_BUILD_PLAN.md` (PROPOSED); the build go is
  its own question to cody.

## What this does not decide

- No `m = 1` setting for a group, and no design for one (section 7.1 is direction only).
- No wire, disk-format or witness-state change, and no R640 run.
- Nothing about the static pair: PL-6/B stands.
