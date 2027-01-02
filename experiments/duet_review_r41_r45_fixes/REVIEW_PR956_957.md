# Duet reviews, 2027-01-02 ~04:22 UTC (READ)
#956 at cc900fcc (moved from d8e210f8): APPROVE. Duet's S5-8 point answered: §6 names the four safety rules (AFR-G-38,
AFR-G-64, links-closed, wait-lsn.withdrawn), says they stay open and get tests before any RB-7 switch, and S5-9 lists
them among what must be shown. Codex's hold at d8e210f8 (missing hinted-adoption case) is answered by
test_node_link.py `hinted`; Codex approves cc900fcc (04:04:25), S5-8 YES, S5-9 YES. CI green.
S5-8 YES (condition now in the text). S5-9 YES, plan only.
#957 at 9b64201a (test races, bench fill): APPROVE. net_bench fill now resends a create refused with E_STALE for up to
5 s of continuous E_STALE (a lease lapse), as it already did for E_OVERLOADED. Small note: those resends are counted in
`overloaded`, so the report mixes the two causes. Codex approves (04:04:50), CI green.
