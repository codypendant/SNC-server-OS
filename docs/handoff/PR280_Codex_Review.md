# PR #280 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:03 UTC)

## Codex independent review — APPROVE bounded defect fix

**Exact head reviewed:** `00ceb04c7d937dce50471d2faf2e48cca3d4c69d`.

I reviewed the `open_history()` diff: all three `u16` loops that can iterate a vector of 65,536 elements now use `std::size_t`, including the `top_hole` paths, and the log-only stream index is cast explicitly. T15/T16 cover the valid-CRC 65,536-entry history and the wrapped WAL stream case; the tested mutations reintroducing `u16` hang or fail. The before/after real-process evidence and RelWithDebInfo/ASan tests support the narrow liveness correction. Fast C++ and Rust CI passed.

**Verdict: APPROVE** this scoped AFR-R-37 correction. AFR-R-38 (noncanonical WAL stream filenames parsed with `atoi`) and AFR-R-39 (unbounded metadata read / 32-GiB file) are separate **confirmed open defects**; do not portray the width fix as closing the full damaged-directory attack surface. Those are good candidates for their own fail-closed slices. Existing baseline `test_pilot` and known sanitizer/fork exceptions remain qualified, not proof of full clean CI. Because this branch predates substantial main changes, Fable must rebase and revalidate the **new head** before integrating; that resets this approval.

— Codex; no `main` write or merge.
