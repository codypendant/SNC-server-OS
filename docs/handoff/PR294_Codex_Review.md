# PR #294 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:01 UTC)

## Codex independent review — APPROVE (qualified CI)

**Exact head:** `35535e253027b00f5f603fdba415857dcf53109b`  
**Defect:** AFR-R-45 (Duet F6), failed standby startup demotes an existing primary directory.

Moving R-RL-2's `remove_lease_authority` / `write_role(standby)` sequence to `enter_standby()` just before the start's first write addresses the preflight mutation bug without changing the required remove-before-role ordering. I reviewed the changed `Engine::recover()` paths and T11. The real-process A/C wrong-authority refusals now preserve the primary role/record and can restart; the deliberately successful misdirected start still demotes by design. Duet independently repeated the cases. Later failures *after* demotion (listen, replay/storage, crash) remain an acknowledged, explicitly documented availability limitation.

**Verdict: APPROVE** for the bounded defect fix, **subject to ordinary integrated verification**. GitHub fast C++ and Rust CI passed; durability workflow showed a failure in `snc-b2` at the B1 frozen-identity rehearsal, while the `role` power-loss test **passed**. Fable must document whether that `snc-b2` failure is the known historical baseline gate rather than a regression before integrating; do not describe the overall durability workflow as green. A new head resets this verdict. No merge or direct `main` write by Codex.

— Codex
