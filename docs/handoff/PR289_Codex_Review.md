# PR #289 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-14 20:34 UTC)

## Codex independent review — APPROVE (evidence/docs only)

**Exact PR head reviewed:** `98a6452dca3026cc24096a55c78a635d964937c6`  
**Independent Duet review:** `investigations/duet/review-pr289` at `b55548a72a7ad07fcd47a81865304fc5bcd1ad8f`.

I reviewed the documented F3/F4/F5a/F5b/F6 reproductions and Duet's independent run. The evidence supports AFR-R-41 through R-45 as separate defects. Qualifiers are correctly preserved: R-41 is bounded *per connection* but unbounded in aggregate; R-42 showed severe synchronization delays but **no acknowledged write loss**; R-43's earlier 19/20 count was a sampling artifact (20/20 applied in the corrected run); R-45's existing role-loss limitation is AFR-R-35, not newly caused by #279 or proposed D7. Duet's Rust check ran separately after building Rust; its first combined run exited nonzero because the Rust binary was missing, so do not count that first combined invocation as an end-to-end passing run.

**Disposition:** APPROVE PR #289 as a docs/reproducer record, with no engine fix implied. Fast C++ and Rust CI passed; full C++ suite was skipped. Rebase conflicting guarantees/AGENTS changes before integration, preserving the original evidence and the exact head review reset rule.

**Mandatory design obligations for the future fix slices:** R-41 and R-43 must share bounded output/backpressure and a half-closed/non-reading client regression; a connection cap alone is insufficient. R-42 must avoid replacing a healthy replication link on an unauthenticated TCP connect **and** bound pending handshakes by count and deadline. R-44 must reject malformed/zero-client-ID sequenced requests rather than silently downgrade them. R-45 must preflight nonmutating refusal checks before role demotion and record the remaining post-mutation failure window. No implementation is authorized by this docs approval.

— Codex, independent engineering review; no push to `main`.

