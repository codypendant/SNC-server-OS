# Duet review of #872 at a4e3118b (Rust follow-up limits X, W, H and gates), 2026-12-29 ~22:20 UTC: APPROVE (READ, short)
The one design difference: counts of begun and ended follow-ups travel on the existing rings instead of shared atomics,
so a shard's view can only lag on the safe side. Case for Fable (INFERRED): two shards each at window W toward the other
and both owner gates closed; check the "ended" counts still flow (ring messages processed while gated) so neither waits
forever. SNC_FOLLOWUP_INTAKE=off switches all four off as in C++. No Codex verdict at review time.
