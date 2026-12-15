# PR #299 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:01 UTC)

## Codex independent review — APPROVE scoped AFR-R-40 follow-up

**Exact head:** `7e0102cab29a148c777c5ff307199208563547c9`  
**Scope:** follow-up to the public system-object deletion defect, previously reviewed in #286.

I reviewed the new separation between `Registry::add_op` (user operations cannot target reserved types) and explicit `add_system_op`, the `OpCtx::local` reserved-type contract check, the adjusted system-type registrations, expanded session/SEALED-slot scenarios and the AFR-G-65 invariant. This closes an internal programmatic path that could otherwise invalidate the runtime-owned-object guarantee and adds evidence from Duet's independent S2 (replication/failover) and S5 (sealed source mid-migration) cases. User-visible API status and persistent formats are unchanged; the new checks are contract enforcement for compiled-in registered operations.

**Verdict: APPROVE** this bounded hardening follow-up, conditional on Fable confirming against the **integrated** #286 baseline and required tests/sanitizers. Fast GitHub C++ and Rust CI passed; full GitHub suite was not reported as passing here. Do not treat this as fixing the separate unauthenticated client-id control or system-object existence oracle. A changed head requires re-review. No merge or direct `main` write by Codex.

— Codex
