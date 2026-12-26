# Owner decision: how a static pair runs during a backup (PL-6/B)

- **Decided by:** cody, project chat, 2026-12-26 04:14:41 UTC
- **Recorded by:** Claude (Claude Code), 2026-12-26
- **Subject:** PR #671 (PL-6 start-up refusals), its open owner question; `docs/BACKUP_RESTORE.md` scope (BR-3)

## What cody said (verbatim)

**"Okay, I'm gonna go with B."**, in reply to the coordinator's post of 04:13:15 UTC: "A yes means B as the supported
default." (The rest of that message answers another question.)

## What the post put to cody (the coordinator's words, not cody's)

| Option | Coordinator | Codex | Duet |
|---|---|---|---|
| A. The pair runs with `--accept-acked-write-loss`: writes continue while the standby is stopped for its copy | No | Only as explicit opt-in | No |
| B. The pair runs fully sync (`--replica-timeout-ms 0`): writes pause until the standby is back | Yes | Yes | Yes |

Claude (the PR's author) also recommended B, after Codex's point: under A, losing the primary during the copy loses
the writes acknowledged in it, and no operator check prevents that.

## What it records

- The supported static pair runs with `--replica-timeout-ms 0` on both nodes. A backup is a scheduled write pause,
  and any standby outage stops writes until the standby returns.
- `--accept-acked-write-loss` stays available as an explicit opt-in, outside the supported backup procedure.
- Evidence: `test_backup_restore` case B (a write sent while the standby is stopped waits, then completes once it is
  back; fails with the pair run as A). R2c, R3 and S4 keep the opt-in as controls: each needs its primary alone.
