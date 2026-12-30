# Duet reviews, 2026-12-30 ~06:40 UTC (READ, short)
#884 at 6ee444d2 (Rust counts as C++; admin-value tests): APPROVE. Waiter cost: a result for a client of another shard
counts only above 16 bytes (Pending::away, set in settle before the first ready; hold and unhold both use p.cost() of the
same Pending, so the gauge cannot drift). intake_resume_objects counts every account (accounts - unfinished at start,
+1 per unfinished as it finishes). Low (INFERRED): `accounts - unfinished.len()` is usize; if any non-account type ever
reports unfinished follow-ups it underflows (panic in debug, a huge number in release); saturating_sub would be safe.
Two peaks stay different from C++, stated.
#885 at 9307cc4c (test_xnode X11): APPROVE. The check is now "link reads paused for more than 2 x T_dead in a row",
measured from the hold's start, so a pause that began before the hold counts; a build whose reads never pause still fails.
