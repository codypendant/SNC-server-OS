# Duet review, 2026-12-31 ~20:20 UTC: #930 at b2d5bd4c: APPROVE (docs, READ)
All six Duet challenges from 12f4b917 are in GAME_WORKLOADS.md: winner's contents and payload checked; old route
never mutates (may replay a known duplicate, else redirect or refuse), tried before and after it learns; eviction
carried across the move and an outdated revision after it is "unknown"; pause after decide, before durable; sessions
stay behind on a move, so a missing session at the new owner gets E_SESSION_EXPIRED and runs nothing (refusal, tested
separately from the application receipt); GW-10 snapshot must contain the account. Fable-seat held 86afb1d4 (20:12:50)
for text; no verdict on b2d5bd4c yet. CI queued at check time.
