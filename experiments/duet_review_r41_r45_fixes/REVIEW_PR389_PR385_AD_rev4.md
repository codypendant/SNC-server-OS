# Duet review: PR #389 at ac4285c7, PR #385 at a9e95e4e, AD design rev 4 at b70bcc75

Heads checked with `git ls-remote` at 15:30 UTC Dec 17: #389 ac4285c73350279ec3a1084ad0a82456c6cc9f4a,
#385 a9e95e4e6e0f42612f15c2d763af9a9a56ff279a. Main b80b3618. Rev 4 is b70bcc75 on
claude/project-thread-jfbjy0 (not a PR when checked).

## #389 (test only): APPROVE at ac4285c7
- CONFIRMED: test_intake and test_xnode both pass at ac4285c7 on a 4-CPU container (one run each).
- CONFIRMED: with the X28 deadline forced to 0 s, test_xnode fails at test_xnode.cpp:1235 and prints
  the new cause line with every field filled. The loop keeps the old predicate (reset the baselines
  while queued < 4096, break once replies and ENDs grew on the same connection).
- Nit N1: the field printed as "stalled" is v0.out.conn, the starting connection id. A label like
  "conn0" would read better. Not blocking.

## #385 (docs only): APPROVE at a9e95e4e
- The new row says #380 and #381 merged before any Codex verdict, and Codex approved both after.
  CONFIRMED: main holds 1845260c (#380) and c7f99de9 (#381). Codex's comments, as Fable filed them in
  1320603d, give APPROVE at 079b9431 and 2597653c.
- CONFIRMED with the GitHub API: #380's description now says exit 33 and keeps the 0.3 s check, as
  Codex asked.
- Main's queue has no pending rows for #380 or #381, so nothing else needs moving.

## AD design rev 4 (b70bcc75): APPROVE
- CONFIRMED: I ran Fable's experiments/afr_cluster_admission/run.sh against the #389 build (main
  c5fc5fd8 plus test-only changes; the engine is the one Fable ran). It printed "all expected outcomes
  held", with the same 24 ok lines as output_fb4f321.txt (only temp paths differ). Every --standby start
  was an entering start, and --adopt-role standby was refused on a tracked directory.
- This matches my reading at 7cbed367 that F-1 is unreachable, now by a run and not only a read.
- The owner record (docs/handoff/AD_Owner_Decision.md) is the coordinator's record of cody's "Yes."
  at 11:22:49 UTC. Per cody's Dec 16 rule I take a yes recorded by Fable as his.
- My earlier condition holds as recorded there: counter mode must stop being the plain default before
  real use, and the start-up warning ships with AD-1.
- Limit: the hand-written role file stays a stated residual. I did not run AD-T2f or AD-T2g, which
  are tests to be written with the build.
