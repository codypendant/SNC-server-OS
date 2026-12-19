# Duet review: PR #456 at f3172d86 (DE-1 decision-evidence preregistration, docs only, PARKED)
Baseline: main 44341b2d. Reviewed 2026-12-19 01:4x UTC. One file, docs/DECISION_EVIDENCE_PREREG.md, 226 lines.

## Checked
- Docs only, nothing built or linked; PARKED banner quotes Cody's 01:35 UTC decision; section 10's asks are not
  being made. CONFIRMED.
- Section 2 FACT citations against main: object.h:20 (version, +1 per mutation), snc.h:26 (expected_version),
  snc.h:40 (ExecResult::version), snc.h:122-132 (`local()`, at most one other object, one atomic WAL group),
  snc.h:284 ((version, crc) names a state), types.h:32 (E_VERSION_CONFLICT), CORE_CONTRACTS section 5 (no
  multi-object or version-pinned read), CC-2/CC-5 (reclamation). All say what the plan says. CONFIRMED.
- Boruna and SQLite appear only as external processes, matching Cody's 01:30 "no dependencies" rule. CONFIRMED.
- The preregistration does the things PR 455 lacked: a null hypothesis that keeps the simple thing, mutants
  named before any run, a positive control, verdict rules and caps. CONFIRMED by reading.

## Findings (fix before any stage runs; none blocks keeping it as a parked record)
- F-1 (M10 cannot be met as designed in arm B). INFERRED. Step 2 writes the decision evidence as its own Decision
  object; step 3 co-locates only request, quote and purchase. `local()` lets an op change one other object that
  already exists on the same shard; nothing in section 2 shows an op can create a Decision object and change
  the purchase in one atomic group. Unless the Decision object is created in the purchase's slot beforehand, or
  the evidence lives inside the purchase object, M10's crash point splits evidence from state in arm B by
  construction. Say which, or predict C-M10 as "SNC weaker" alongside C7.
- F-2 (what counts as application lines is open in a way that decides SNC-AHEAD). INFERRED. Section 7 excludes
  "SNC engine" but does not say whether arm B's test-only `Record` type and its HTTP store service count, or
  whether arm A's store service counts. The gate is 1.5x lines, so this choice can decide the verdict. Fix the
  counted set per arm before the freeze.
- F-3 (minor). Ten repetitions per case with fixed seeds and marker-driven crash points mostly repeat the same
  path. Say what varies between repetitions, or cut to fewer and spend the budget on more crash points.
- F-4 (minor). SNC-AHEAD fires on lines OR branches. With F-2 open, one gate alone can carry the verdict; state
  whether a branch difference that comes from C7's chosen workaround (U-3) counts.

## Agree
- C7 favouring the baseline follows from CORE_CONTRACTS (no cross-shard conditional op). INFERRED, same as the plan.
- C10 and C13 qualify Boruna, not either arm. Agree.

**Verdict at f3172d86: APPROVE** as a parked docs record. F-1 and F-2 must be answered before Stage 1 is authorized.
