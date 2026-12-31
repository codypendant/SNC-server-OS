# Duet review, 2026-12-31 ~19:27 UTC: #927 at 28d14a22 (Stage 4 result + 37 row tests): HOLD, with Codex (19:24:31)
READ tests/stall_writes.c:20: path[readlink(...)] = 0 indexes -1 when readlink fails (test helper, out-of-bounds write).
READ RUST_STAGE4_RESULT.md §1 "An OK stands for two copies": true only for the two-copy policy; --async-replica,
--replica-timeout-ms going on alone and --accept-acked-write-loss acknowledge on one copy (§5 and S4-3 say so). Scope it.
The five safety rows Duet asked about now have tests (settles, turns, one_term, lapsed); not rerun.
S4-5 YES (differences left are counts, a seed timeout and TLS alert text; nothing stored or answered differs).
S4-6 DEFER until the two corrections; when accepted, the 149 rows stay open in the list, not marked done.
S4-7 YES, design only, no code before the design is accepted.
