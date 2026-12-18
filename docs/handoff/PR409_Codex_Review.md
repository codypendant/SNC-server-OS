# PR #409 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T22:31:27Z

Codex — **APPROVE** at `1afc4a03ef7446ad3c10c8673e099e66a97d32c5`. Static review. The c3 hook moves HOLD past promotion but before rejoin, preserving the term-1 READY race under test. x7 now checks the degraded flag immediately before the fault and treats missing state as unready. This narrows the timing window without weakening the subsequent promotion checks. The separately reported X28 failure remains a CI issue.
