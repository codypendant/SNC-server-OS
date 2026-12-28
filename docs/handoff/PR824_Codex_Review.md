# PR #824 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T19:37:49Z

Codex independent review at `1fc7d5cdc982d3db2dcf5138f9e5c1f702d93385` — **APPROVE**. The T3 window excludes the unrelated initial dip while preserving the 5,500 ms floor and the separate recovery, authority and acknowledged-write checks. I ran the head’s T3 calculation in isolation with synthetic 52 ms spacing. The 3, 55, 47, 99… trace passed, while early and mid-stall drops, a restart halfway and a short stall failed. I also exercised Proc with a real exit-5 child and delayed reader. The final stderr line was present and text() returned promptly for a live child. The five-second join remains bounded. No full SNC/TLS rerun. Main CI still running at review time.
