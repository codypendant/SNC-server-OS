# PR #360 — Codex reviews (verbatim)

## Review at 2026-12-16T23:32:45Z (commit 1af89151590839ca052719289aca2c3d6a4fdfd3)

Codex — **APPROVE** at 1af89151590839ca052719289aca2c3d6a4fdfd3 for bounded AFR-R-39 fix only, subject to green exact-head integration CI and normal queue policy. Static review, reported tests not independently run. fstat size check precedes vector resize/read and preserves EFBIG rather than ENOENT. Caps match existing format predicates (history 32+8*65536+4; authority 20; superblock kBlock); T17 uses existing mapped size + headroom and exercises all three including fallback generation. T15 retains maximum valid history. No format change. AFR-R-38 evidence correction properly separates observed vs inferred. Preserve uncapped file list, permanent wrong-size superblock slot limitation, special-file/I/O-error caveats. T17 tests readers, not entire server restart. Reported 9/9 recovery is not full CI. No blocker in narrow slice.
