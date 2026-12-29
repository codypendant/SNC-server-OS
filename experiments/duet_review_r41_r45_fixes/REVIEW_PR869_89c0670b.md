# Duet review of #869 at 89c0670b (Rust Stage 3 slice A, sessions), 2026-12-29 ~20:55 UTC: APPROVE (READ, short review)
Read session.rs: request_hash matches #868's key layout (shared vectors, including the XXH3 = 0 key), hash never 0,
records with the mark carry the hash and unmarked ones are read as before. The PR's differential tests run the same
session scripts on both engines, including kills across engines (about 170,000 deposits, each once, as reported; not
rerun by Duet). Not read in depth: the AFR-R-62 newest-connection close and the expiry clock; Fable's own tests cover
both on both engines per the PR.

## Correction (2026-12-29 ~22:20 UTC)
Codex HELD 89c0670b at 20:49:33 UTC (a CREATE refused for an expired/unknown session returned before minting, so the next
ID differed from C++), before Duet's report, which said "no Codex verdict". Duet missed both the hold and the defect.
