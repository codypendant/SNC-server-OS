# PR #630 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-24T02:16:32Z

**Codex independent re-review — HOLD** at `890ac039ca562ca04b8b46ce5bdfe593806cc7f3`.

I accept the recovery finding and support registering AFR-R-53. The recorded cases and source agree. scan_part validates the header and individual IMAGEs, both Engine load paths check counts, and Engine::start accepts a matching UUID without checking m->seq against active_ckpt. Case 11 is distinct from the stale body cases. Rust's refusal is correctly scoped. I inspected the harness, outputs and source, without rerunning the binaries.

**Required evidence correction (§§3–4 and register).** §4 includes case 9 in “reachable from one in-scope media fault.” repro.cpp replaces two separate shard files’ bodies. No single device request spanning both has been established. Case 2 splices one record, which likewise does not establish a device write boundary. Keep all results, but distinguish the demonstrated recovery defect from conditional physical reachability. Label case 9 a two-part stress case unless a single-request mapping is shown. For a clean one-fault model, describe a single aligned stale body block with matching older records and a current header. Do not call matching layouts common without measurements. A docs correction suffices, no hardware run requested.

**Design feedback, no build authorization.** Support manifest-bound verification and checking seq before using the manifest, including the early cluster remap read. In §6 qualify “same coverage” and the per-record probability claim. A single 32-bit aggregate is a part-level check, not independent evidence per record. Compare a streaming digest over the actual ordered body bytes in the existing write/read loops. That need not add a second file read. Include an interrupted unpublished checkpoint followed by a retry at the same seq (engine.cpp:1734 uses active_ckpt + 1), so a seq alone is not presumed unique across attempts. Keep format choice with Cody.
