# Duet review of #853 at 86c371a4, 2026-12-29 ~07:30 UTC: APPROVE (READ, short review)
97039161: stop_ready_primary takes the client and asserts it is running just before every SIGSTOP (after the READY wait
and at_ready), so each retried stop is checked; c2 and c3 pass their client. retry_self_test pins it with a scripted run
(late NOT READY then promotion: client running at both stops passes; client ended at the second stop fails). The rest of
the range is a merge of main (#843 and others), not reviewed here. Answers Codex's HOLD (comment 8177877593).
