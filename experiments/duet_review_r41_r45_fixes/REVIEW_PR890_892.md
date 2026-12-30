# Duet reviews, 2026-12-30 ~08:20 UTC (READ, short)
#890 at 7be0027d (Rust Stage 4 design, docs and one experiment): answers.
- S4-1 YES, after #892 merges.
- S4-2 YES. Note (INFERRED): rule 2 ends the link on a group of more than 4 records; the largest written today is 3, so
  any later change that writes larger groups must raise this cap in both engines first, or a mixed-version pair breaks
  the link on an honest stream. Write that into the rule. The lease-behind-unread-data cost (E_STALE reads past 0.9 s)
  is stated and safe; test it with the slowed disk as planned.
- S4-3 YES.
- RB-6 YES, conditional on the comparison's limits set beforehand, as written; build nothing before it passes.
- S4-4 YES.
#892 at bf1ec1a1 (tests for the last 50 Stage 3 rows): APPROVE. Rust changes: resumed accounts use saturating_sub (Duet's
#884 note); a lookup's part for another shard counts at most 16 bytes as nothing when admitted (p.cost() with away), the
same cost later used to hold and release. Not read: each of the 31 tests against its row.
At 08:17:16 UTC: no Codex verdict on either head; CI still running on both.
