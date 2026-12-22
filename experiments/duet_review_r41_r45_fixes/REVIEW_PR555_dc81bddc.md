# Duet review: PR #555 (docs: README, STATUS, refound and Rust readiness records brought up to date) at dc81bddc
Head confirmed via the API just before writing: dc81bddc, base de8a498c. Docs only, 4 files. Codex: no verdict on
the PR yet (no comment or review).

## Every changed claim, checked (CONFIRMED)
- PRs 332 (9fef56f), 344 (ddc8632), 357 (3b83346, merged 2026-12-17) are the TLS slices S1-S3, all merged.
- "without --tls-dir every listener and dial is loopback only": RAN on main's binaries. snc_server --host 0.0.0.0,
  snc_server --leases 10.1.2.3:7499, snc_ctl --control 10.1.2.3:7000 and snc_witness --host 0.0.0.0 each refuse
  with the loopback-only message.
- "the Rust server has no authentication": RUST_TRANSITION_READINESS.md:115 ("It lacks authenticated transport").
- B1: 214,323 vs 20,885 (10.26x), 106,576 vs 11,325 (9.41x), QUALIFIED NARROW, 120 s vs 133 s, build 25316b6,
  closed 2026-12-13: matches TRACK_B_B1_Closure_Record.md (we checked it for #551).
- PR 331 merged 6220474 on 2026-12-16; Codex APPROVE at 4d8e4c9b; Duet approved the same head (our REVIEW_PR331.md,
  commit a129fd0e). b940dad and ded04ab exist with the stated subjects.
- Refound PRs 488 (c9475a4), 490 (7a938b9), 495 (b5b2aec), all merged 2026-12-20.
- The README line "media corruption in the middle of a WAL segment is treated as a torn tail, so acknowledged writes
  after it can be lost" stays, and is still true: we reproduced it tonight on main (AFR_D02_PREREAD_238f2975.md).

## Notes (not blocking)
- N-1: AFR_AUTHORITY_REFOUND.md drops "restore stays out of contract until the build merges with its tests" and
  says only that it is built. The register row it points to (SNC_GUARANTEES.md, the witness-restore row) still makes
  support conditional on that merge, and the PR rightly leaves it alone. A reader of the refound doc now sees "built"
  with no contract status. One line pointing to the register row ("contract status: unchanged, see the register")
  would keep the two from reading as if restore were already supported.
- N-2: no other stale "in review", "not built" or "no result" phrases remain in the README at this head (grep).

**Verdict at dc81bddc: APPROVE.**
