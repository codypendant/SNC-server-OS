# Duet view on PR 605's six decisions (PL-1 to PL-6), design at `a55b4cf5`

Asked by cody 2026-12-23 17:54 UTC, from Fable's six-point summary. Labels: VERIFIED (read in code or run by us), INFERRED (argued, not run).
Our verdict on the design stays HOLD at `a55b4cf5` (REVIEW_PR605_a55b4cf5_r2.md, H-1).

| # | Our view | Cost | What could go wrong |
|---|---|---|---|
| PL-1 adopt the lease | Yes | 1 s start wait (design); up to 1 s more in B2 failover (design); **reads also stop when the standby is lost, until the witnesses grant DEGRADE** (design section 6, not in Fable's summary) | Nothing built yet; the safety argument is INFERRED. The gap is real: we reproduced 3 of 3 (VERIFIED) |
| PL-2 SNCREPL5 + cutover | Yes, after H-1 | Upgrade needs a short full outage; Ack grows 24 to 32 bytes | "or fenced" lets a restarted old-build primary serve stale reads (register AFR-R-12, VERIFIED text; outcome INFERRED). The cutover is an operator rule only |
| PL-3 L = 1 s, no flag | Yes | Cannot be tuned for a slow link; a lapse answers E_STALE briefly (HYP in design) | Changing L later needs a new wire version |
| PL-4 E_STALE, client fails over | Yes, with every client updated | E_STALE exists (`types.h:39`, VERIFIED); today `net::Client` fails over on E_STANDBY only (`client.cpp:163`, `:342`, VERIFIED) | Any other client (Python tools, user code) sees E_STALE as an error until changed |
| PL-5 CLOCK_BOOTTIME, drift < 5% | Yes | One clock read per request (HYP: noise) | Drift beyond 5% or a hidden VM pause: two primaries undetected (stated). 0.9 factor matches the standby read lease (`replication.cpp:933`, VERIFIED); 5.26% bound (arithmetic VERIFIED) |
| PL-6 R-10, R-11 separate | Yes, soon | Async and no-witness pairs keep losing acknowledged writes until then (register, VERIFIED text) | They are data loss, worse than stale reads; only outside the reference configuration |

"Nothing frozen changes": the replication Ack frame and wire version do change (PL-2). We found no frozen rule that forbids it, but it is a wire change cody is approving.
