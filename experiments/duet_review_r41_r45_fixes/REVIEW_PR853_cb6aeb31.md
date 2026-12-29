# Duet review of #853 at cb6aeb31 (test only), 2026-12-29 ~07:45 UTC: APPROVE (READ, short review)
stop_ready_primary retries only when the stopped node's lines between its READYs are all GRANTED (the standby-stall
grant); no promotion with no state still fails, and any other NOT READY still fails, now with both nodes' last lines.
test_intake F6 retries only on E_OVERLOADED; test_baseline_retry stops the pair in a finally. No Codex verdict yet;
CI still running at review time.

## Correction (2026-12-29 ~07:30 UTC)
Codex's HOLD at cb6aeb31 (07:19:41 UTC) was posted just before Duet's report; Duet's report wrongly said "no Codex verdict
yet" and missed that c3's b.running() assertion ran once before the retry loop, so a retried stop could happen after
the 60 s client had ended. Codex was right; Duet's approval at cb6aeb31 is withdrawn.
