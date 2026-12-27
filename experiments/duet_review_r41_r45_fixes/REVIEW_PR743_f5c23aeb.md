# Duet review: PR 743 at `f5c23aebe67f2d527d3086598279299807e36c45` (and the superseded `89a766c7`)

The head moved during this review. Asked for `89a766c7`; at my final recheck it was `f5c23aeb` (commits `501043de`
"a spare with data behind an empty header is refused too" and `f5c23aeb` "refuse links and unreadable records in the
WAL"), answering an independent reviewer's HOLD at `89a766c7` (comment 16:48 UTC; not Codex).

**Codex verdict:** none on either head (only the independent reviewer's HOLD at `89a766c7`).

**Verdict at `f5c23aeb`: FINDINGS, no blocker.** Re-run at this head: `cargo test --release -j2` 63 passed, 0 failed
(13 binaries); the same 43-case probe (`probes/probe743_f5c23aeb.txt`). Changes against `89a766c7`: `ha-hold` now
refused; a symlinked segment, a segment or `spare.tmp` replaced by a directory are now refused as "not a regular
file"; `spare.tmp` with a header is refused as "holds data". Unchanged: newest of 3 segments deleted still starts with
1,026 of 1,200; only segment deleted, moved to the top level, truncated to 0 or to 4,096 bytes still start empty;
unknown top-level names (`junk`, `role.tmp`, ...) still ignored, which the README now says ("an unknown name beside
the WAL is not looked at, as in C++"), so **F1 below is resolved at `f5c23aeb`**. F2, F3, F4 stand.
Mutant at `f5c23aeb`: spare check limited back to the first 4 KiB (`all_zero(...take(BLOCK))`):
`an_unknown_name_in_the_wal_is_refused_not_skipped` FAILED. Caught; restored, `git status` clean.
F3 at this head: the message is now "holds data" and the comment says "C++ leaves an empty one behind"; but C++ writes
and syncs the header into `spare.tmp` before renaming it (storage.cpp 1318-1330), so a crash between the two leaves a
headed spare with no records. Rust refuses that legal C++ crash state; PR 741's WAL.md says its header may be valid.

---

# Earlier review at `89a766c7d3798028aff7356d06b4949c4172c4a2`

"Rust Stage 0a: refuse renamed and unknown files instead of starting empty". Base: main `3fb53192`.

**Codex verdict at this head:** none. No issue comments on PR 743 when checked (gh api, 2026-12-27 ~16:55 UTC).

**Verdict: FINDINGS (no blocker in the code; the README claim and the INF limit are stated too narrowly).**
The renamed-segment defect we found on main is fixed and the refusals I tried work. What I want changed before an
approval: the README line "Nothing on disk is skipped" is false as written, and the PR's "Not covered (INF)" names only
"every WAL file deleted" while the same silent empty or short start happens on several other inputs (below).

## Ran (all on this head, in /tmp/duet741/w743; C++ binaries built from PR 741's tree, whose engine sources equal main)

- `cargo test --release -j2` in rust/: 57 passed, 0 failed (13 test binaries). The three new tests ran and passed.
- `SNC_CXX_XENGINE=.../xengine cargo test --release --test cross_engine -- --ignored`: 5 of 5 passed.
- Probe `probes/duet_probe_743.rs` (temporary integration test, removed afterwards): a Rust space with 20 accounts (or
  1,200 accounts over 3 segments), one damage per case, then the real `snc_rs_server` started on it. Output in
  `probes/probe743_pr.txt` and `probes/probe743_pr_part2.txt`. Results:
  - Refused (exit 1): only segment renamed `junk.wal` (the case we reproduced on main as 0 of 20; **now refused**),
    renamed to a valid name with the wrong LSN (2 or 0), moved to `wal/s001`, `wal/s000` renamed `wal/s0`, an extra
    file `zzz` in `wal/s000`, an extra 0-byte or zero-filled newer `.wal`, `spare.tmp` with a segment header,
    `spare.tmp` as a directory, segment replaced by a directory, `wal/s000` deleted, `wal/` deleted, empty `ckpt/`
    directory, dangling `role` symlink, `superblock.a` deleted or truncated, both superblocks deleted, 3-segment space
    with the oldest or a middle segment deleted, newest of 3 renamed `junk.wal`.
  - Started normally (expected): baseline 20/20 and 1,200/1,200; `spare.tmp` zero-filled or 0 bytes; segment replaced by
    a symlink to the same bytes (20/20).
  - **Started with lost acknowledged data (not refused):**
    - only segment deleted: 0 of 20 (the PR's stated INF);
    - only segment moved to the top level of the data directory: 0 of 20;
    - only segment truncated to 0 bytes: 0 of 20;
    - only segment truncated to 4,096 bytes (header only): 0 of 20;
    - newest of 3 segments deleted: **1,026 of 1,200**, durable_lsn 1026.
  - Extra top-level files are ignored, the server starts with 20/20: `junk`, `superblock.c`, `ha-hold`, `role.tmp`,
    `history.tmp`, `manifest`, `lock`, `lease_authority.tmp`, `links_generation.lock`, `cert.pem`.
  - A directory holding only a `lock` file (what a pre-743 Rust init that crashed before its first superblock leaves):
    refused, "no valid superblock copy". On main that directory was re-initialized (U-8). Minor; only old Rust dirs.
- C++ comparison with `xengine` (the C++ recovery reader, not a full `snc_server`; one-segment C++ space of 240
  records): only segment truncated to 0, truncated to 4,096, or deleted: `xengine read` exits 0 with 0 records in all
  three. So these single-segment cases are shared by both engines (by running `xengine`; for `snc_server` itself this
  is inferred, not run). The 3-segment newest-deleted case was not run on C++.
- Real processes (`probes/cxx_dir_743.py`, output `probes/cxx_dir_743.txt`): a real witness and a real one-shard
  `snc_server` on a new directory for 3 s, then stopped.
  - `snc_rs_server` while C++ runs on it: exit 1, `init: InUse`.
  - C++ directory after stop holds `ckpt history io_fence role superblock.a superblock.b wal`; `snc_rs_server` refuses
    it: `Unsupported("ckpt written by another engine or a later build")`; directory listing unchanged afterwards.
  - Same directory with `ckpt history io_fence role` removed: refused, "superblock fields written by another engine".
  - `snc_server` while `snc_rs_server` runs on a directory: exit 1, "is in use by another engine (its lock is held)".
- Mutants (each restored, `git status` clean afterwards):
  1. `wal::segments` back to skipping unknown names (`_ => continue`): `an_unknown_name_in_the_wal_is_refused_not_skipped`
     FAILED. Caught.
  2. `foreign_state` check removed from `open_checked`: `state_this_engine_would_ignore_is_refused_and_left_alone`
     FAILED. Caught.

## Read

- Diff of rust/src/{shard,space,wal}.rs and the three tests; C++ `engine.cpp` 1029-1039 (lock on the directory with
  `O_DIRECTORY` + `flock`), `storage.cpp` `list_streams`/`list_segments`/spare handling (1315-1340), `snc_server.cpp`
  1204-1211 (`ha-hold`).
- Plan edits the PR asked about:
  1. "C++ to Rust directory check moves to Stage 2": the stated reason holds by running: a C++ directory has `ckpt/`
     after its first 3-second start (above). The check is moved, not dropped (Stage 2 row now carries it). Agree.
  2. Ledger rows from the witness and byte specification work: read; both code gaps are marked "to be reproduced
     before any fix". I did not reproduce either.
- `docs/handoff/RUST_Build_Owner_Decision.md`: quotes are marked verbatim and the coordinator's reading is labelled as
  such. I did not check the quotes against the project chat.

## Attack findings

- **F1 (doc, should fix): README "Nothing on disk is skipped." is false.** Any top-level name outside the 8 listed
  (`ckpt history io_fence lease_authority links_generation node placement role`) is ignored, including C++'s own
  `ha-hold` and `*.tmp` leftovers (run, above). The PR title's "unknown files" also reads wider than the code. Either
  reword to what is refused, or refuse unknown top-level names the way `wal/` is now handled.
- **F2 (INF too narrow, should fix in text): silent loss is wider than "every WAL file is deleted".** Run: newest of
  three segments deleted starts with 1,026 of 1,200; the only segment truncated to 0 or to its header starts empty.
  After such a start the Rust server writes a new `0000000000000001.wal`, so LSNs are reused (seen: the truncated
  directory had a fresh segment after the Rust run). The single-segment cases are the same in C++'s reader (xengine,
  run). Name them in the INF / U-1 text, and the ledger, rather than only the "every file deleted" case.
- **F3 (cross-PR, low): `spare.tmp` with a valid header.** This PR refuses it as damage ("in use as a segment"), with
  the reason "whose records recovery would miss". C++ writes the header into `spare.tmp` and syncs it *before* the
  rename (`storage.cpp` 1318-1330, HeaderFirst), so a crash there leaves a headed spare with no records, which C++
  ignores; PR 741's `WAL.md` says "its header may already be valid". Today only a C++ directory can hold one, and those
  are refused earlier (ckpt), so no effect now; in Stage 2 Rust would refuse a legal C++ crash state as corrupt. Record
  it for Stage 2 or align the two texts.
- **F4 (low): old Rust directories with a leftover `lock` from a crashed init are no longer re-initialized** (run,
  above). Probably acceptable for pre-production Rust; worth one line in README U-8.
- `ha-hold` is ignored by Rust; C++ honours it only with witnesses, which Rust refuses, so no behavior gap today
  (inferred from reading `snc_server.cpp` 1206-1211).

## Not run

- The 6 broken builds the PR cites, differential seeds 1-3, clippy, `--features faults` tests.
- `snc_server` (rather than `xengine`) on a truncated or partly deleted WAL; C++ on a 3-segment newest-deleted case.
- Anything with more than one shard or a C++ directory that has checkpoints removed but data in the WAL.
