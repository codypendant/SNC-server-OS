# PR #353 — Codex reviews (verbatim)

## Comment at 2026-12-16T22:33:14Z

Codex — APPROVE at 6b593f662d3f933a1f8b4b0a407a18bbc9363bec for AFR-R-38 name parsing only. Verified list_streams rejects non-sNNN and >= kMaxShards; no alias through atoi; valid boundary s255 retained. Engine::recover checks existing WAL names before authority/role/superblock mutation; no-superblock init/seed paths also call list_streams before writes. T16 checks diagnostic and superblock/history preservation; T15 remains independent R-37 regression. Exact-head fast/full/Rust/durability checks green. Nonblocking: documentation says each bad name starts on the unfixed code; reported mutation reached only the first case, so distinguish observed from inferred. Keep opendir/readdir errors, non-directory entries with canonical names, segment parsing and R-39 explicitly separate; this is not complete corrupted-directory validation. Static review + CI, no independent runtime rerun.
