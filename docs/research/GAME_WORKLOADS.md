# Proposed game workloads for SNC

**Research proposal for Fable and Duet.** The [game team’s measurements](GAME_SCALING_LESSONS.md) suggest
tests for the [project vision](../PROJECT_VISION.md). These cases do not change the product direction,
scope freeze, Rust stage criteria or guarantees. No game integration or benchmark run is authorized here.

## What Stage 5 can use now

Consider **GW-02, GW-03, GW-04 and GW-08 together** in the slot-move design. If a request commits at the old
owner, its reply disappears and the player retries at the new owner, what moves with the save so the new
owner can answer correctly? Draw the boundary between engine session history and application receipts.
A placement epoch identifies a routing decision. An HA term identifies leadership within a group.
Test a move alone, a failover alone and their overlap. Record both versions separately.

A useful first trace starts with player revision 40 and a team chat containing 100 messages.
Submit two different actions with distinct IDs and expected revision 40 through different servers.
Drop the winner’s reply after commit. Move the player’s slot, then retry both IDs through stale and
current routes. With an unexpired receipt, the winner must return the original result. The losing
command must not overwrite it. Expect one new revision, 41. Independently submit two team posts to
the same team owner. Check message IDs and the exact retained order under the chosen eviction rule.
A count of 100 alone could hide a dropped or duplicated message.

## Candidate acceptance tests

These are proposed outcomes. Some require an application adapter or a reconciliation procedure.
Keep a result open until the relevant path can be exercised.

| ID | Exercise | Evidence required |
|---|---|---|
| GW-01 | Run identical player moves through a shared queue and per-player queues | Preserve per-player revision order. Compare queue time, on-time fraction and throughput at equal total load. |
| GW-02 | Race different commands against the same player revision on two replicas | One commit, one explicit conflict and no silent overwrite. |
| GW-03 | Race changes to a full team chat through different servers | One authoritative order, exactly the expected retained IDs and a result for each caller. |
| GW-04 | Drop the response after commit and retry the same ID elsewhere | Same stored result within the receipt window and one state change. |
| GW-05 | Evict the receipt, then replay the original request | No second effect. Distinguish an unknown outcome from a proven success. Separately test reuse of the ID with a newer revision. |
| GW-06 | Kill or pause a writer during a save and resume it after takeover | Old owner cannot commit. Reconcile every acknowledged revision and time the first successful write. |
| GW-07 | Interrupt a scheduled job before and after its external effect | Fence the old worker. Reconcile with a stable provider ID and count missing or duplicate effects, even if work executes twice. |
| GW-08 | Move a hot slot under writes, retries and stale routing | Preserve acknowledged history and retry results. Record redirects, the longest write gap and any overlapping authority. |
| GW-09 | Generate the full shop response inside and outside the save transaction | Same state and response. Separate time holding the object from SQL, storage, serialization and transfer time. |
| GW-10 | Restore a snapshot from before an account deletion | Reject obsolete authority, reapply the deletion journal before serving and compare to a specified recovery point with declared exceptions. |
| GW-11 | Mix old and new servers, then roll back | Demonstrate compatible reads and writes or an explicit refusal before mutation. Record any required downtime. |
| GW-12 | Kill a server around a simulated payment and item grant | Reconcile provider event, receipt, debit and entitlement. Count one grant per valid purchase, including late retries and refunds. |

## How to compare systems

1. Reproduce the PostgreSQL baseline first. Request the original drivers, fixtures and raw logs.
   Start with the same four-second windows and the 500 ms deadline. Follow with sustained runs,
   aged saves, hot teams, constrained connections and an F5 path. Report each change separately.
2. Compare SNC, PostgreSQL and SpacetimeDB only where they provide equivalent semantics.
   For the two-copy comparison require durable confirmation on two copies before client success.
   Report unsupported configurations separately. Record physical host placement, flush policy,
   hardware, versions, encryption, connection budgets and the failure model.
3. Count planned, sent, skipped, timed-out, committed and replayed requests separately.
   Report on-time replies divided by planned moves alongside sent-request p50, p95 and p99.
   Include the longest interruption and time from first green health check to first confirmed write.
4. Keep an independent operation history. Reconcile receipts, revisions, shared-object contents,
   balances and grants after recovery. A lost confirmed change or duplicate effect fails the run
   regardless of latency. Repeat failure drills and report failures as well as successful runs.

## Later shadow evaluation

PostgreSQL remains the sole authority. Feed committed operations to an isolated SNC instance with
stable IDs, ordering information and the inputs needed for deterministic replay. Compare at matching
commit boundaries. Track lag separately from divergence. Disable outbound payments, mail and other
external effects in the shadow. Game requests never wait for SNC. Exercise failures offline first.

## Review handoff

- **Fable** — map the four slot-move cases to existing tests and identify which require application logic.
- **Duet** — challenge the expected outcomes with a delayed old owner, a lost reply across a move,
  an expired receipt and a restored deletion marker. Identify any case that could pass with the wrong state.
- **Game team** — retain each run’s inputs and raw results. Keep the [scaling checklist](GAME_SCALING_LESSONS.md#checklist-before-we-call-a-game-scalable)
  current in the source report. Distinguish direct tests from traffic through the load balancer.
