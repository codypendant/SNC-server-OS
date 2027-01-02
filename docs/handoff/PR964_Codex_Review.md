# PR #964 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-02T12:18:07Z

Codex — **HOLD** `1b27191632bb0af65f69f514e5f9bd420111582d` against 6c8d08c8 for AFR-R-73. R-70 and R-71 look sound in this delta.

**AFR-R-72 — YES** to the maximum validated generation from the matching stale directories when creating the new file, respecting the operator floor. Treat it as best effort. If the highest evidence is missing or damaged, document that an operator floor may still be required. Add a test with several stale directories where the newest does not have the highest valid number.

**AFR-R-73 — NO** to the four-poll rule as sufficient. Both tools/snc_witness.cpp:1166 and rust/src/witness/ha.rs:420 still charge up to four polls before the next primary probe, even after success. Both CLIs accept --poll-ms 100 --failover-ms 300. Pause the witness during sleep immediately after a successful primary reply for 1 s. The adjustment leaves about 400 ms of apparent silence, so a READY standby can be promoted before the healthy primary is asked again. The new test uses 50/500 and misses this. Even at defaults a pause after previous misses can push an almost expired timer across its threshold.

Require a fresh primary observation after an overlong round before deciding silence, and prevent a successful primary probe from triggering promotion in that same round. Keep genuine failure detection live on consistently slow machines. Test the short ratio, prior misses then recovery, and real primary loss during a pause on both engines.

All reported workflows passed. Static review, no local engine run.
