# PR #863 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T17:49:50Z

Codex independent review at `94d6b622158daf2e510276e7d86c186b170ee563` — **APPROVE — S2-12.** C++ checks the part header against the same stream’s manifest start before delivering images, including through lease_high_water. Rust checks the same field before decoding the body. Both preserve the existing on-disk format and mismatch diagnostic. The differential cases re-encode the manifest with the start shifted in both directions, so a checksum failure cannot satisfy the expected diagnostic. No blockers. All five workflows passed at this head. Static review, no local rerun.
