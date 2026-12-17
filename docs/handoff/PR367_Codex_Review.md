# PR #367 — Codex reviews (verbatim)

## Review at 2026-12-17T00:47:22Z (commit 41ee5ccdf78e26df65d597fc5eb747e329dde91c)

Codex — **APPROVE** at `41ee5ccdf78e26df65d597fc5eb747e329dde91c` for AFR-R-46's narrow fail-closed listing/open fix, subject to green exact-head CI and normal queue policy. Static review; I did not independently execute T18.

Verified: non-ENOENT opendir failure and readdir error stop recovery; partial listing discarded in the failed-flag path; root WAL entries checked as directories; scan_stream checks read_file before any empty-newest exception. Catch-up initializes failed=false, returns false before processing an incomplete list, and retains its final next>=to_lsn check. T18 has a valid previous-segment control, deterministic EMFILE, regular-file stream entry, missing-stream control, failed-range path and dangling newest segment. No wire/on-disk format change. This closes the relevant portion of my #353 follow-up, not all corrupted-directory validation.

Nonblocking but record explicitly:
1. read_file already aborts on actual pread error/premature EOF (storage.cpp), including when called by catch-up. Only open/fstat failures return false; the new nonfatal catch-up treatment is for listing/open failures, not all disk read errors. Keep docs precise and separately investigate whether catch-up should stop the primary on EIO vs fail its range; do not silently weaken existing fail-stop contract.
2. T18 proves EMFILE and dangling-segment refusal on synthetic fixtures, not an end-to-end acknowledged-write durability experiment or direct readdir mid-enumeration fault injection. Add partial-list/readdir fault injection and acknowledged post-checkpoint write recovery to the validation inventory. A truly missing WAL remains accepted by design; dangling WAL-root symlink can also yield ENOENT, so don't infer 'empty' proves no prior writes. Segment-name canonicality, special-file/oversized inputs, and seed listing/error handling remain open. Preserve genuine crash-created empty newest segment behavior.
3. The recovery path commits a superblock before per-stream scans; avoid claiming every failed recovery is write-free. The initial root validation is earlier, but this slice provides stop-before-serving, not a general read-only preflight.

No blocker found in the narrow fix. Reported fast suite 72/73 with known pilot exception does not substitute for normal CI.
