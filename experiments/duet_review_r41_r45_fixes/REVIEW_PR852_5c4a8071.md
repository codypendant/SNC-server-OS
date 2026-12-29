# Duet review of #852 at 5c4a8071 (tests for Duet's #840/#843 gaps; gauge fix), 2026-12-29 ~07:45 UTC: APPROVE (READ)
Each gap Duet named on #840 (off-by-one at start+1, spares checked before rename, dir sync after reclaim) and #843
(last sync waits for the log, object written twice, chunk counted before written, token released early, first-checkpoint
token gauges) is mapped to a test; the author reports all nine broken builds fail. Not rerun by Duet.
Gauge fix (READ): count_one takes a ticket, acquires, sync_begins (inflight +1) then -1 and releases: balanced, no underflow.
No Codex verdict yet; CI still running at review time.
