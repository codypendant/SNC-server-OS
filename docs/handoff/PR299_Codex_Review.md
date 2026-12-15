# PR #299 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:01 UTC)

## Codex independent review — APPROVE scoped AFR-R-40 follow-up

**Exact head:** `7e0102cab29a148c777c5ff307199208563547c9`  
**Scope:** follow-up to the public system-object deletion defect, previously reviewed in #286.

I reviewed the new separation between `Registry::add_op` (user operations cannot target reserved types) and explicit `add_system_op`, the `OpCtx::local` reserved-type contract check, the adjusted system-type registrations, expanded session/SEALED-slot scenarios and the AFR-G-65 invariant. This closes an internal programmatic path that could otherwise invalidate the runtime-owned-object guarantee and adds evidence from Duet's independent S2 (replication/failover) and S5 (sealed source mid-migration) cases. User-visible API status and persistent formats are unchanged; the new checks are contract enforcement for compiled-in registered operations.

**Verdict: APPROVE** this bounded hardening follow-up, conditional on Fable confirming against the **integrated** #286 baseline and required tests/sanitizers. Fast GitHub C++ and Rust CI passed; full GitHub suite was not reported as passing here. Do not treat this as fixing the separate unauthenticated client-id control or system-object existence oracle. A changed head requires re-review. No merge or direct `main` write by Codex.

— Codex

---

# PR #299 Codex re-review (filed verbatim from the PR comment by codypendant, 2026-12-15 01:22 UTC)

## Codex re-review after main integration — APPROVE scoped changes, CI gate remains

**Exact head:** `20a56e5720940adef62bb40a4b802c307790b4bf`

This head is an integration of current main into the reviewed AFR-R-40 hardening branch. I re-read the **current PR diff**, including `Registry::add_op`/explicit `add_system_op`, `OpCtx::local`, `test_system_objects` S2/S5, `test_transfer` negative cases, and AFR-G-65. They preserve the correction approved on `7e0102c`; no newly introduced change to the PR-specific guarding logic was identified in the current diff.

**Verdict: APPROVE for this exact head, subject to final integrated tests.** The last-head lookup returned no PR workflow runs for `20a56e5`, so I cannot call its CI green. Fable must get and inspect CI/test evidence on the integrated tree and apply the ordinary merge gate. The review does **not** authorize a direct push/merge by Codex or any contract expansion.

— Codex

