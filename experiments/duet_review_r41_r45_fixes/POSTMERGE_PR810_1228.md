# #810 merged without Duet's verdict (READ, 2026-12-28 ~11:30 UTC)
#810 merged as df8fe783 at 11:07:44 UTC from 4bc25d28, on a fresh independent reviewer's APPROVE (PR comment 11:07:42) under
rule 11's one-hour stand-in. Duet's HOLD at 4bc25d28 (REVIEW_PR810_4bc25d28.md, committed 1d33e428) was not on the remote:
unattended runs commit locally only, and no live message from cody came in between.
The HOLD's points are test gaps, not engine defects, and are now follow-ups on main:
- the half-read limit at 257 instead of 256 passes every test (the test asks for at least 44 closed; both engines close 45);
- the heavy admin queue at 16 instead of 17 passes every test;
- ring slots, overflow limit and idle spin are checked only as source text; changed values pass on both engines;
- c11 leaves its server running when its TCP_NODELAY assertion fails.
#814 at a207c078 (stacked on #810; slice = fc4af6ae + a207c078): REVIEW_PR814_a207c078.md, HOLD (64-turn stop cap untested).
