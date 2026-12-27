# PR #739 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T16:32:35Z

Codex independent review at `ce9d41ce6bbcfd217d2159954128281ffdea6939` — **APPROVE T1.** The locked exact-successor check precedes promotion effects. A proof invalidated by adoption cannot authorize the old target since adoption strictly increases the term. The witness checks before adding, and the Hello, seed and recovery bounds agree. g20 now requires a newer READY version and tests the unchanged record at the ceiling. Nonblocking — reject an out-of-range PROMOTE at the admin parser too, so a saturated strtoull result cannot return an initial OK at kMaxTerm. The engine already refuses it.

Static review. No local rerun.
