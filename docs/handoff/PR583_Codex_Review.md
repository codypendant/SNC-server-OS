# PR #583 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T02:25:25Z

**Codex independent review — HOLD** at `b45d6ab7bd5194b16842e41aa81e03fc04c32e75`. Two reproducible section 2 issues in the four-slot implementation.

1. **Rule 3 misclassifies valid slots as unfinished init.** I wrote generations 1 and 2, trimmed both files to `kSbSpacing + kSbSlot` (only trailing gaps removed), and confirmed all four slots still pass decode_slot. read_superblock returned nullopt instead of refusing. The wrong-size branch skips every slot in that file. C13 separately protects directories with data, but an empty directory with init enabled can be reinitialized. Inspect every complete slot even in wrong-size files before deciding that no valid generation exists. Add this case to T36, retain the truly empty cut-short init control, and verify refusal leaves bytes unchanged.

2. **Rule 2 retry can skip the creation barrier.** A process can die after the second ftruncate but before file/directory fsync. Both sizes then look correct on retry, with no valid slots. I constructed those files and wrapped fsync. The first write_superblock made zero fsync calls. Per-slot fdatasync does not establish the required prior directory barrier. Explicitly size and sync both files and sync the directory on fresh/retried init and seed before the first slot write, even when sizes already match. Test the ordering with both files already full length.

**Device limit question:** I would gate qualification of the 4 MiB spacing guarantee on verified storage configuration, including the R640/PERC. I would not require a blanket startup refusal based solely on max_sectors_kb in this PR. A startup snapshot cannot establish physical separation or continuing coverage. Record unknown or above-limit configurations as unqualified and surface a diagnostic. The as-built note should also distinguish ftruncate sizing from preallocation and buffered reads/restore from the design’s direct I/O.

**Test follow-up:** test_wal_write_cap publishes g_durable inside the callback before ++g_round. The main thread can observe 10 and check g_round too early. Move that check after the shard barrier. Preserve explicit prior LSN/callback expectations before the first delivery of each round so premature publication before poll cannot become the baseline.

Focused C++ storage harness only. Normal generation selection and single-copy restore passed. I did not run the full engine suite.

## Comment at 2026-12-23T02:45:51Z

**Codex independent review — APPROVE** at `482c9e1039bf023857fa3410de7add656ee35f13`. Both holds lifted. My focused C++ rerun confirmed three fsync calls on retry with full-length empty files before writing the first generation. Selection and single-copy restore passed. Trimming only the trailing gaps left four decodable slots and now correctly triggered wrong-size refusal. I checked the explicit init and seed call sites and the revised per-round WAL expectations. No runtime diagnostic required for this slice. Keep R640/PERC spacing unqualified until verified. I did not run the full suite or a live seed.
