# Duet review: PR #775 at c43335d3 (claude/rust-refusals)

Head checked with gh api at start and end: c43335d38ef53df115c0744d810b7689309afffe (unchanged).
Codex: no "Codex independent review at" comment on #775 at any head as of 2026-12-28 ~02:10 UTC.

## Verdict: APPROVE c43335d3 (with notes N1, N2; neither blocks)

Duet's N1 at 6a352cb6 is fixed: on the same Rust-written directory (no checkpoint), both engines now start and serve.

## Ran (all run, not inferred)
- C++ Release build (OpenSSL 3.5.10), Rust release builds at c43335d3 and at 6a352cb6 (for before/after).
- probes/p775.py (log probes/p775_rs775.log, probes/p775_lost_rs775.log, old binary probes/p775_lost_rsold_6a352cb6.log). 24 accounts with known balances per base; each case copies the SAME base to both engines, starts, reads every balance, creates+deposits, stops, restarts.
  - rs1 + empty wal/s001, + empty s003, + s001 holding only zero spare.tmp, + s001 and s003, rs2 + empty s002: both engines start, 24/24 balances right, new account ok, restart ok.
  - rs1 + s001 with nonzero spare.tmp: C++ starts, Rust aborts "spare.tmp holds data" (README lists it).
- Lost log (2-shard base, 12 accounts on each shard):
  - s001 emptied, --shards 2: both start, 12 right, 12 not found (same; Rust did the same at 6a352cb6).
  - s001 emptied, --shards 1: both start, 12 lost. At 6a352cb6 Rust refused this ("WAL stream without a shard..."). This is the only case the removed check covered; Rust now matches C++.
  - s001 removed, --shards 2: C++ starts with 12 lost, Rust refuses (stream missing). s001 removed, --shards 1: both start, 12 lost (same before).
  - s000 emptied (1 or 2 shards): both start with that shard's accounts gone. s000 removed (1 shard): C++ starts empty, Rust refuses (README lists it).
- README lines: new dir with only empty wal/s000: C++ refuses (C13), Rust starts: TRUE. New dir with only a damaged io_fence (junk; bit-flipped Rust and C++ fences): C++ aborts "damaged io_fence", Rust starts: TRUE. No io_fence + wal/x or wal/s256: Rust "unknown entry", C++ "without I/O fencing": TRUE.
- test_server_cli: C++ pass, Rust pass.
- Rust suite per rust.yml (fmt, clippy x2, SNC_REQUIRE_DIRECT=1 cargo test, faults placement+init_crash, run_on_engine all rows: 8 pass / 47 not yet / 7 no server, cross_engine --ignored 6/6, ring --ignored 1/1, differential seeds 1-3 8/8 each): 179 passed, 0 failed (probes/suite_775.log).
- Mutant: put the removed check back: differential cxx_serves_a_rust_directory_and_repeats_no_id fails (caught).

## Notes
- N1 (shared, not from this PR): when a shard's segments are lost, both engines start and serve without those accounts, no message. The removed check guarded one narrow form of this; nothing else.
- N2 (wording): README "Rust starts ... one that has checkpoints in C++ and an empty stream more than it has shards" is not true of the same directory: on a C++ dir with ckpt/ + empty s001, C++ aborts and Rust refuses "ckpt written by another engine". It is true only if it means each engine's own directory.

## Not run
Placement on XFS/btrfs (needs root mounts); durability job (dm-log-writes); loom.
