# Duet review: PR #331, R-0 Rust storage fault tests

Reviewed head: refs/pull/331/head = **f424bf64** (base main d523c6c5). Checked against my R1-R3 and M1 notes
(REVIEW_RUST_R0.md) and the merged criteria (#329 b940dad6).

**Verdict at f424bf64: APPROVE.**

## Engine changes (read)
- `rust/src/wal.rs`: write and sync now fail with distinct messages ("WAL write" / "WAL sync") (R1). A recovery read
  error is `OpenError::Io`, no longer `Corrupt` (R2/R3). Segment creation steps carry their own context labels.
- Failpoints are behind the `faults` Cargo feature; without it `fault()` is `Ok(())`, so release builds carry none.
- The mutation commits are reverted: `git diff f6adc940 f424bf64 -- rust/src` is empty, so the engine at the final
  head is the engine of the earlier full pass (f6adc94) and of the final pass (f2b8d2e). f2b8d2e..f424bf64 is results only.

## Reproduced locally (CONFIRMED, 12 of 12 runs PASS)
This container has loop devices but no device-mapper, so I ran only the failpoint cases, with the server built
`--features faults` at f424bf64 (results/c7_failpoints_local_f424bf64.jsonl): header-write-run, header-write-open,
set-len-open, leftover-remove-open, leftover-sync-open, dir-sync-open, each unarmed control plus armed.
- Run case: SIGABRT with "WAL segment rollover failed: segment header write", 0 acknowledged lost.
- Open cases: exit 1, never served, each with its own step label ("segment sizing", "leftover segment removal",
  "leftover segment directory sync", "segment directory sync"); the clean restart recovered every acknowledged op.
- M1 is closed: set-len and the leftover removal and its directory sync now have failpoints and pass.

## Not reproduced (no device-mapper here)
sync, recovered-sync, read, eio, enospc, rollover. I read the CI results only (c7-f6adc94.jsonl and c7-f2b8d2e.jsonl,
29 of 29 PASS each) and the mutation files. Their claims are consistent with the code I read; I did not rerun them.

## Notes (non-blocking)
- N1: in the final run (f2b8d2e) the sync case saw EROFS, not EIO, because ext4 aborted its journal first, and
  recovered no unacknowledged deposit. The README says so. The engine is identical to f6adc94, where the sync case
  showed the kernel's EIO after a successful 4096-byte pwrite, so the stronger evidence applies to this head.
- N2: the README says cody approved R-0 on 2026-12-15 at 22:30 UTC. Duet has no record of that approval; Duet's
  records from that minute are cody's OpenSSL 3.5 LTS choice (22:29:27) and his yes on the build rules (22:38:40).
  Worth cody confirming, or linking the record.
- N3: the leftover cases' unarmed controls also log one "segment header write" open failure. That is the setup step
  that creates the leftover, not a failure of the control; a comment in c7.py would save the next reader a question.

## Head moved to 4d8e4c9b while I wrote this (2026-12-16)

4d8e4c9b changes only bench/results README wording, rust/README.md wording and one c7.py reporting line
(`recovered` is null when a balance is unreadable, instead of counting it as 0). The pass/fail check (`bad`) is
unchanged, no engine file changed, and the correction narrows the mutation claims: only the sync mutation measured a
lost acknowledged deposit; the header-write-run and read mutations failed because the restart refused the log.

**Verdict at 4d8e4c9b: APPROVE**, same findings and notes as above. My local runs were at f424bf64; the one c7.py line
that changed affects only the `recovered` field.

## N2 closed: cody's answer (2026-12-16 00:37:06 UTC)

Asked whether he approved running the R-0 storage fault tests, cody answered, verbatim: "Yes, I approved it".
(The reply matches a suggested reply word for word, so it may have been a tap.) The README's statement of cody's
approval stands. This records an answer; it authorizes no merge.
