# Duet review: PR 743 at 345bdc8b38b1077639cc150e4ef33426674e7222

Head moved during the review (1d613fc2 -> 345bdc8b at 18:49Z). Runs below were redone at 345bdc8b except the C++ server
runs (C++ source is the same in both heads: the commit touches rust/ and docs only).
Codex status: no "Codex independent review" comment on PR 743 at any head (checked just before finishing).

## Verdict: FINDINGS (one, small, not reachable in service today)

**D1. A cut-off atomic group: Rust gives its LSNs out again; C++ does not.** (run + read)
At 1d613fc2/345bdc8b, `wal::scan` ends the log at the group's first record, so `next_lsn` = that record's LSN.
C++ `scan_stream` sets `last_lsn` to the group's last whole record and lists the group's LSNs in `holes`
(storage.cpp scan_stream; engine.cpp:1400 `next_lsn = max(last_lsn + 1, ...)`), so C++ continues after the group.
The behavior list row `contract.storage.log.incomplete-group` says the same: "dropped as a whole and its positions are remembered".
Ran: shared vector `wal_torn` (group torn at LSN 3). Rust server opened it, wrote one object, and named its new
segment `0000000000000003.wal`. C++ xengine `read` then aborts: "WAL gap before segment (spec C4): .../0000000000000003.wal".
So README line 32 ("dropped as a torn tail, as in C++") and `torn_group_ends_the_log` (asserts next_lsn 3; C++ would
be 4, inferred from source) pin a behavior that is not C++'s, and leave a directory C++ refuses. Not reachable in service
today: Rust writes no groups and refuses every C++ directory (ckpt). Fix: continue after the cut group (next LSN = its
last whole record + 1) and assert 4, or write it down as a difference. Plan rule says match, so the first.

## Damage cases (all RUN on real servers; Rust dirs made by snc_rs_server, C++ dirs by snc_server --shards 1 with a lone snc_witness lease authority; objects counted by GET of every acknowledged CREATE)
| Case | Rust 345bdc8b | C++ snc_server |
|---|---|---|
| 3 segs, newest deleted | starts, 800/1200 | starts, 800/1200 |
| 3 segs, two newest deleted | starts, 400/1200 | starts, 400/1200 |
| 3 segs, newest cut to 0 / 4096 | starts, 800/1200 | starts, 800/1200 |
| 1 seg, deleted / cut to 0 / cut to 4096 | starts, 0/400 | starts, 0/400 |
| newest moved to top level of dir | starts, 800/1200 (1 seg: 0/400) | same |
| newest renamed .bak | refuses (unknown entry) | refuses (abort after listening, unknown entry) |
| spare.tmp = existing segment's header + zeros | refuses ("holds data") | refuses ("spare names an existing segment") |
| spare.tmp = valid header for next LSN + zeros (legal C++ crash state) | refuses | starts, all objects (adopts spare) |
| spare.tmp = valid header for next LSN + nonzero bytes | refuses | starts, all objects |
At 1d613fc2 the header-only spares were accepted by Rust (all objects); 345bdc8b refuses any nonzero spare.
F2a/F2b: not refused; written down (README U-1, plan ledger Stage 0) as a limit, and it IS the same as C++ by these runs.
Rust is stricter than C++ on spares (refuses a state C++ adopts); recorded for Stage 2; no C++ directory opens in Rust today anyway.

## Ran
- cargo test --release (whole suite) at 1d613fc2 and 345bdc8b: all pass; cross_engine --ignored with C++ xengine at 1d613fc2: 5 pass.
- Mutants (restored after, worktree clean): unknown name -> skip: caught by `an_unknown_name_in_the_wal_is_refused_not_skipped`;
  GROUP_NEXT run -> refuse: caught by `torn_group_ends_the_log`; spare check from byte 4096 (old rule) at 345bdc8b: caught by the same recovery test.
- Probes: out/probes/damage.py (+ outputs damage_rust*.txt, damage_cxx.txt, spare_*.txt), torn_group.py (+ torn_group*.txt).
## Read
wal.rs diff (segments, scan group loop, only_stream_0), shard.rs lock/foreign_state, space.rs foreign_state; C++ storage.cpp list_segments, SegmentWalk, scan_stream, spare_taken_for, engine.cpp next_lsn; README U-1, ledger rows.
## Not run / inferred
C++ next LSN = 4 on wal_torn is read from source, not run through a C++ server (it has no checkpoint/role files). Fable's
"spare proves a missing segment -> C++ refuses" case not rerun. No faults-feature clippy, no differential run.
