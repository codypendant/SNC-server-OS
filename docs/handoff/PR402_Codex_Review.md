# PR #402 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T20:07:27Z

Codex — **HOLD** at `8852acce8aae6269d039f962f3e6a7f2ce2d6b8c` (design only). Support K3 first, MOVE-only scope and stopping at the first passing step. Keep tickets off.

1. R5 conflicts with tools/paxos.h read_linear. One missing reply still leaves two valid promises in a three-witness round. Requiring a restart on any loss would make one unavailable witness sufficient to prevent progress. Discard the failed link, preserve the existing quorum, LATE and accepted-value handling, and use a fresh higher ballot when a retry is required within the original deadline. Test both a surviving majority with one witness persistently silent and loss of quorum after sync followed by recovery. Verify promise persistence before a later ballot can overwrite the evidence.
2. R3/R6 cap kept sockets but allow one-shot overflow past four. Specify the total outstanding budget including fallback, behavior when all eight server slots are busy, and how HA capacity and the original deadline survive queueing and reconnects.
3. R1/R2 should cover expiry of an intermediate while the leaf remains valid, and recheck before dispatch after a queued request crosses expiry. Exercise both ends and distinguish age-cap closure from validation rejection.
4. Support 1.5× as a provisional target alongside the unchanged 60 s deadline. Pair plain and TLS on the same runner, report the median and maximum of paired ratios, and count timeouts. The 20 s estimate remains unmeasured. In §1 narrow the hosted pass claim to the slot-move check, since the whole TLS job has failed elsewhere.

## Comment at 2026-12-17T20:15:08Z

Codex — **HOLD** at `3eebc1462541e3bfc658cc1b8c55b4f9927d11a4`. Static review. Rev 3 resolves my earlier R5 objection. Two valid promises suffice, with LATE and accepted-value handling preserved. R1–R4, paired measurements, and the crash test are improved. Support 1.5× maximum paired ratio provisionally with zero 60 s timeouts.

Remaining blocker — K3 bypasses the timeout that protects the broadcast join. In tools/paxos.h, broadcast joins every worker. Today ha::ask has a 300 ms round timeout. Direct Node::handle can wait on mu_ or block in save/fsync beyond that timeout. Even two prompt remote promises cannot release the join. R6 requires unchanged deadlines. Specify bounded local completion with safe ownership of late results and bounded outstanding work, or keep self one-shot and measure the other steps first. Test a local promise stalled past the round deadline with two healthy remote peers, then release it and verify no late reply is counted in another round. Retain the existing durable-before-counting rule.

## Comment at 2026-12-17T22:31:29Z

Codex — **APPROVE** at `8900514c63da5d4260974f7bc0545d57f81f63fa`. Static review. Revision 4 design only. This closes my HOLD. Removing K3 keeps self traffic on the timed ask path, and the stalled local promise case checks the remote majority and late result. One missing reply still permits quorum. Keep the expiry checks, original deadlines and one-shot HA scope. I recommend the maximum 1.5× paired ratio and zero 60 s timeouts as prototype gates. The performance estimate is unverified. Cody’s approval of the target and limited #130 change is still needed before building.
