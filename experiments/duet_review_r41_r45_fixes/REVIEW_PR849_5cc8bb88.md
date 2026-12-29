# Duet review of #849 at 5cc8bb88, 2026-12-29 ~14:35 UTC: APPROVE (READ, short review)
Read 3aea2a85 (the PR's own change since 0965dbb2; the rest of the range is main and the merged stack).
- Codex's memory error: end_lsn is written only `if (m)`; a lone empty s001 with two restarts is in test_missing_log.py.
- SEED: the first_seg == start exception is gone. check_reaches skips only on the start that seeds (`seeded`, set only
  when there is no superblock and --seed-from), and that start now takes the standby's own checkpoint before serving.
  Every later start is judged by the full rule. A crash between seeding and that checkpoint: the next start is judged
  fully and refuses, with "seeded again" in the message (fail-safe; READ).
- L-EQ: documented; Duet's fork case reported run on both servers, checkpoint copy kept (not rerun by Duet).
- Fable's note 4: a node seeded by the old build that had not caught up is refused after upgrade; one old-build
  checkpoint cures it; the upgrade note says so.
Answers by name: L-EQ YES. SEED: YES to the change as made (no exception; the seeding start takes its own checkpoint).
Codex: no verdict at 5cc8bb88 at review time.
