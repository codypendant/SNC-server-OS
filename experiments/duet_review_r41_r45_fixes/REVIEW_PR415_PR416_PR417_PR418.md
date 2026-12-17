# Duet review: #415, #416, #417, #418

- Baseline: main 3688368c (#412).
- Written at about 23:55 UTC on a server refresh with nobody there. Committed locally only.
- Builds: Release with OpenSSL 3.5.10, one per PR head (/home/user/b415 to b418).

## #415 at e568b991 (AFR-R-48: reclaim and recovery check the next segment's header): APPROVE

This is a product fix. A stray file under a canonical segment name could make checkpoint reclaim delete a live segment, and acknowledged writes were then lost silently. Recovery also skipped segments by trusting the next name.

The fix:
- Checkpoint now deletes segment i only if segs[i+1] has a valid header for this stream, space and first LSN.
- scan_stream skips a covered segment only when a later real segment starts at or before from_lsn.

Results:
- CONFIRMED: test_afr_r33 passes at e568b991, including T22 and T23.
- CONFIRMED mutant M1: removing the header check in Engine::checkpoint fails T22 ("recovered 8000 of 8050 accounts").
- CONFIRMED mutant M2: making scan_stream's `covered` trust names again also fails T22, with the same 8000 of 8050. I didn't check whether T23 alone catches M2, because T22 stops the run first.
- CONFIRMED probe, my own code, not committed: T22's stray followed by three rounds of restart, 3000 writes, a checkpoint and 50 more writes. Every round recovered all accounts: 8050, 11100, 14150, then 17200 of 17200. By round 1 the stray was gone from the segment list.

Notes:
- N1 (by reading, minor): `held` still counts by name, so a stray can shift the standby retention budget by one segment. The effect is only on retention, not safety.
- N2 (by reading): a stray in the middle of the uncovered range is fatal on recovery ("bad WAL segment header"), which T23 shows. That is fail-closed. An empty stray at the newest name passes as a crash-created segment, and my probe shows no loss in that case.

## #416 at 13873883 (TLS evictions get their own refusal-log rate limit): APPROVE

- The change follows our #400 note E1. The log key is now (evicted, ip), so an eviction is logged even when a refusal from the same address was logged within the minute.
- CONFIRMED: test_tls passes via tls_variant.sh at 13873883.
- CONFIRMED mutant: passing `false` for the eviction fails the new check at test_tls.cpp:199.
- E1 is only partly closed (by reading): evictions are still limited to one line per address per minute, so a flood from one address shows one eviction line a minute. The counter I suggested is still not there. Not blocking.

## #417 at aa9968e1 (test_xnode X28 counts from the stall): APPROVE

- On main, rp and es start at 0. If Out::buf was already over 64*64 bytes on the first check, frames encoded before the stall satisfied the wait at once. Starting from the counters at the stall fixes that. The change is test-only.
- CONFIRMED: X28 passed 5 of 5 plain and 3 of 3 under tls_variant.sh at aa9968e1, each in about 1 s.
- Not run: I didn't reproduce the old failure.

## #418 at 90391b3b (q5 FAIL-EVIDENCE output): APPROVE

- CONFIRMED: q5_kill_kill and q5_kill_stop pass at 90391b3b. The engine at this head matches main's src.
- CONFIRMED by forcing the evidence path: I made the second wait_state return None. q5_kill_kill then FAILs and prints a FAIL-EVIDENCE line with each witness's state, node 0's STATUS timings and the logs.

Notes:
- N1 (by reading): SNC_TRACE=1 is now the default for every scenario in this file, not only q5. Tracing changes timing for all of them. INFERRED to be small; the two q5 scenarios passed with it on.
- N2 (by reading): the evidence is popped from the result before the --json file is written, so the JSON artifact doesn't carry it, only stdout does.

## Not reviewed

- The kept-connections TLS slot-move build on claude/project-thread-50vmj3 isn't in the queue. #402 says a build needs Cody's yes, and I haven't seen that yes.
- Rule 9 as revised after Codex's HOLD on #414.
