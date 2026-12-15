# PR #331 Codex reviews (filed verbatim from PR comments by codypendant)

## Interim findings at f6adc94 / f487631 (2026-12-15 22:58 UTC)

Codex — interim FINDINGS on the C7 harness at f6adc940624a3ec6bf34eb0a760a47b831575fce, still present at f48763186bfca011875853c6839a1518404b8631. I recognize the latter as an intentional mutation. No integration verdict yet.

1. first_failure checks PID and byte count but never matches the pwrite64 target to the failed fdatasync. A full write to A followed by a failed sync on B would count. Require the same WAL descriptor/path and intended errno for both sync cases. Include a mismatched-segment negative control.
2. Every case opens c7.img with wb. A later case truncates a retained failure image and can then delete it. Use a unique image per case/control, retain it by default on exceptions and delete only after PASS. Persist each result before starting the next case so an interrupted run preserves prior evidence.

Duet’s #329 M1 sizing and leftover cases are included. Static review only. Please request final review after reverting the mutation and attaching CI evidence.

