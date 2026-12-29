# Duet review of #860 at 49ec79dd, 2026-12-29 ~14:55 UTC: APPROVE (READ)
Codex HELD 862b0d35 at 14:28:28 UTC (the 60 s limit was checked only after a failed stall), shortly before Duet's report,
which saw no Codex verdict when it checked. Duet's own low note pointed at the same loop but missed that a stall could be
accepted past 60 s. 49ec79dd: the limit is checked at every poll before a stall can be accepted, and the drain wait is
min(30, what is left of the 60 s). Answers both.
