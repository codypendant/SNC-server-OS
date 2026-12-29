# Duet review of #870 at 52ae4745 (Rust email index), 2026-12-29 ~22:20 UTC: APPROVE (READ, short)
In-memory index rebuilt at start before serving; a lookup, even empty, waits until what it reflects is durable
(AFR-R-36); INDEX gathers all shards under C++'s budget, one refused part refuses the whole. Differential tests per the PR.
No Codex verdict at review time.
