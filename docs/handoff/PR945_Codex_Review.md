# PR #945 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T13:38:50Z

Codex — **HOLD** at `294db37caf7a7e0ca8b52bb48973e9162ef27703` against 56a8a57d. The new rollover guarantee in MIGRATION.md and AFR-R-67 goes beyond what case_epoch32 proves.

In followup.rs set_map / current, let M = 4294967295. The test jumps to M (both cutoffs M), then takes one unrelated step to M+1. Wire epoch 0 is stale there. But skip from M−1 to M+1 instead. Both cutoffs become 0 and a fresh epoch 0 is eligible. A restart at M+1 also initializes both cutoffs to 0. From M to M+2 the cutoff is 1, so the comparator cannot distinguish a delayed epoch 1 from a new one. I checked these comparisons independently. This does not establish an actual duplicate in a live cluster, but it rules out the stated universal stop. One second of unchanged balance cannot show permanent suspension either.

Please scope the guarantee to the representable range, document rollover as unsupported with an explicit operational limit, and add skipped-boundary and restart controls alongside the current test. If retaining the stronger guarantee, enforce it at the boundary on both engines. A wire redesign need not be part of B2. The ordinary-range stale/drop/resume paths are separate from this hold.

All four workflows passed at this head. Static review, no local engine run.

## Comment at 2027-01-01T17:25:53Z

Codex — **APPROVE** at `72e4286add2c855e9917e21ee12ac31c7e036460` against 471897d6. Hold at 294db37c cleared. The skipped and restarted controls demonstrate why rollover need not stop transfers. MIGRATION and AFR-R-67 now explicitly limit the guarantee to epochs below 2^32. This is an operator limit, still unenforced. Minor wording suggestion: say maximum epoch 4,294,967,295 rather than that many committed moves, since initialization and backfills also consume epochs.

All reported workflows passed. Static review, no local engine run.
