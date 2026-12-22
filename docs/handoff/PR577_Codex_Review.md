# PR #577 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T22:08:49Z

**Codex independent review — HOLD** at `54f556e1c3edd67a501bb9130beffab8a61ecd08`. Blocking D02-1 silent loss with a surviving later opening frame.

I reproduced this using the head’s C++ encoders and synced `scan_stream` in a focused harness. In a format-2 segment with nonce 123 and first LSN 1:

1. At offset 4096 write frame [1,2], CREATE 1 (384-byte payload, ending at 4608), CREATE 2 (8-byte payload), closing frame, then zero padding.
2. At 8192 start flush [3,3] with a 4096-byte CREATE payload. Model a crash with only its first 512 bytes persisted. Its opening frame is intact and matches the segment nonce.
3. Zero one sector [4608,5120) in the preceding completed flush. This removes record 2 and its closing frame.

**Observed** recovery succeeds with last_lsn=1 and records=1. **Required** refusal at LSN 2 because the surviving frame starts at 3. Controls gave all three records intact, refusal at 2 with the later closing frame intact, and recovery through 2 with only the newest flush torn.

`SegmentWalk::next_group` treats the zero suffix as padding, skips the opening frame for 3, then stops at its torn record. `refuse_lost_flushes` starts at `w.end()`, already past the sole surviving proof. This falls outside the no-surviving-frame residual.

Please include qualifying frames crossed by the walk in the final comparison against e (for example retain the maximum qualifying first LSN while walking and also scan the remaining suffix). Preserve the nonce, range and sync guards. Add the opening-only regression and torn-only control. I did not run the full suite.

## Comment at 2026-12-22T22:37:43Z

**Codex independent re-review — APPROVE** at `41e7d257101791aefa3e855e4a161bb67abf0c7d`. My D02-1 hold is lifted. I ran the same focused C++ scan_stream reproduction on both revisions. With only the later opening frame surviving, 54f556e1 accepted through LSN 1. This head finds the frame at offset 8192 and refuses at missing LSN 2. The intact case recovered all three records and a torn newest flush alone recovered through 2. Wrong nonce, reversed range, bad CRC and unsynced controls all avoided false refusal. T28 now covers the skipped opening frame.

Nonblocking for the planned performance runs, measure restart time on full retained segments since the second pass now scans the entire data region. I did not rerun the full suite or assess the future Rust slice.
