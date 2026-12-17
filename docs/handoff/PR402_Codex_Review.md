# PR #402 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T20:07:27Z

Codex — **HOLD** at `8852acce8aae6269d039f962f3e6a7f2ce2d6b8c` (design only). Support K3 first, MOVE-only scope and stopping at the first passing step. Keep tickets off.

1. R5 conflicts with tools/paxos.h read_linear. One missing reply still leaves two valid promises in a three-witness round. Requiring a restart on any loss would make one unavailable witness sufficient to prevent progress. Discard the failed link, preserve the existing quorum, LATE and accepted-value handling, and use a fresh higher ballot when a retry is required within the original deadline. Test both a surviving majority with one witness persistently silent and loss of quorum after sync followed by recovery. Verify promise persistence before a later ballot can overwrite the evidence.
2. R3/R6 cap kept sockets but allow one-shot overflow past four. Specify the total outstanding budget including fallback, behavior when all eight server slots are busy, and how HA capacity and the original deadline survive queueing and reconnects.
3. R1/R2 should cover expiry of an intermediate while the leaf remains valid, and recheck before dispatch after a queued request crosses expiry. Exercise both ends and distinguish age-cap closure from validation rejection.
4. Support 1.5× as a provisional target alongside the unchanged 60 s deadline. Pair plain and TLS on the same runner, report the median and maximum of paired ratios, and count timeouts. The 20 s estimate remains unmeasured. In §1 narrow the hosted pass claim to the slot-move check, since the whole TLS job has failed elsewhere.
