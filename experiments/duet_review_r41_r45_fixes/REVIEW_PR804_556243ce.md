# Duet review of #804 at 556243ce (revision 3, READ, 2026-12-28 ~19:55 UTC)
Earlier hold (275024e5): counts stale; two waivers not asked. Both answered:
- Counts: 249 rows, 150 yes, matching main's list after #805 (Duet recount: 150 / 74 / 25); #826's 152 is named.
- The waivers are now questions: S1-6 (ten broken builds no test catches) and S1-7 (ID minted twice, a test on Rust alone).
- New S1-8: exempt 22 rows whose behaviour acts but whose exact number only numbers.rs compares.
- Stage 2 entry questions name the >2 MiB C++ flush and AFR-R-64; AFR-R-63 and #800's loosened check are named as open.
Finding (S1-6): the list includes "749: the WAL sync left out", with "only a power cut shows it; that is the job of
dm-log-writes". If the dm-log-writes job (rust.yml, durability) was not run against a build without the sync, that is not
shown either way; if it was and passed, a Rust that never syncs passes every test. Not run by Duet (needs root and device mapper).
Also "the stop is looked for after the poll": the independent reviewer forced it by hand (--spin, CPU burners), so it is not a
race a test cannot force; it drops requests that arrived before the signal (none run).
Duet's answers: S1-1 yes; S1-2 yes for the 18 without config.mint_local; S1-3 no; S1-4 no; S1-5 yes, with the two entry
questions settled before Stage 2 code; S1-6 yes except the missing WAL sync: defer it until the dm-log-writes job is shown to
fail on a build without it; S1-7 yes; S1-8 yes.
Codex: last HOLD at 275024e5; none at this head. Verdict: APPROVE the document at 556243ce, with the S1-6 point above.
