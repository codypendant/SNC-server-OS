# Proposed game workloads for SNC

**Research proposal for Fable and Duet.** The [game team’s measurements](GAME_SCALING_LESSONS.md) suggest
tests for the [project vision](../PROJECT_VISION.md). These cases do not change the product direction,
scope freeze, Rust stage criteria or guarantees. No game integration or benchmark run is authorized here.

## Questions for the Stage 5 design

Consider GW-02, GW-04 and GW-08 as proposed slot-move tests. A placement epoch identifies routing
authority. An HA term identifies leadership within a group. Exercise a move alone, a failover alone
and their overlap, recording both versions separately. GW-03 needs a chat implementation and can
wait for an approved application trial.

### What a retry can recover

Under [SNC retries](../RETRIES.md), a matching replay of the latest recorded sequence can return
status, object ID and version without the original result bytes. An older sequence may get
`E_REPLAYED_OLD`. Sessions stay behind on a slot move. A request arriving at the new owner with
a missing session gets `E_SESSION_EXPIRED` and executes nothing. Neither error proves the original
operation succeeded. Check this after a real move, including a late request from an older connection.

For the proposed application test, store a bounded set of receipts in the player object. Commit
the operation ID, request identity and answer bytes with the save. A fresh session must check
that receipt before comparing the player's revision. Carry the revision in the application command
so an engine version check cannot reject a valid repeat first. Reject mismatched reuse of a retained
ID. This design still needs evidence that the receipt survives replication and migration.

### A trace that can detect the wrong winner

1. Begin at revision 40. Send distinct actions with distinct IDs and the same expected revision
   through two servers. Use distinguishable outcomes and capture the committed winner and original
   answer independently before dropping its reply.
2. Move the slot. Retry each ID through the old route before and after the old owner learns the
   placement change, then directly at the new owner. After handoff the former owner must never
   mutate the save. An authorized former owner may replay a known duplicate from its retained
   session before redirecting new work. Otherwise expect a redirect or refusal.
3. Test both an engine resend and application reconciliation through a fresh session. While the
   receipt remains, require the winner’s original application payload byte for byte, excluding
   transport and replay markers. Require an explicit revision conflict for the loser. Compare the
   full save to the winner’s expected state at revision 41. Check that neither retry changed it.
4. Repeat with a small receipt count bound. Commit enough later actions to evict the winner before
   handoff completes. Preserve the eviction order across the move. If a time limit is tested instead,
   carry the original deadline across the move and let it pass in transit. An outdated revision after
   eviction leaves the outcome unknown. Never mint a replacement ID automatically.
5. Separately, pause the source after it decides a write and before durability. If handoff completes,
   resume the source and verify that the old epoch cannot commit the pending write. If handoff must
   wait, record the barrier and verify only one outcome after release.

For GW-03, start with 100 team messages and submit two posts through different servers. Compare
the retained IDs and their order against the eviction rule. A count of 100 can hide a lost post.

## Candidate acceptance tests

These are proposed outcomes. Some require an application adapter or a reconciliation procedure.
Keep a result open until the relevant path can be exercised.

| ID | Exercise | Evidence required |
|---|---|---|
| GW-01 | Run identical player moves through a shared queue and per-player queues | Preserve per-player revision order. Compare queue time, on-time fraction and throughput at equal total load. |
| GW-02 | Race different commands against the same player revision on two replicas | One commit, one explicit conflict and no silent overwrite. |
| GW-03 | Race changes to a full team chat through different servers | One authoritative order, exactly the expected retained IDs and a result for each caller. |
| GW-04 | Drop the response after commit and retry the same ID elsewhere | One state change. Test latest-sequence metadata replay separately from byte-for-byte application payload recovery using a retained receipt. |
| GW-05 | Evict the receipt, then replay the original request | No second effect. Distinguish an unknown outcome from a proven success. Separately test reuse of the ID with a newer revision. |
| GW-06 | Kill or pause a writer during a save and resume it after takeover | Old owner cannot commit. Reconcile every acknowledged revision and time the first successful write. |
| GW-07 | Interrupt a scheduled job before and after its external effect | Fence the old worker. Reconcile with a stable provider ID and count missing or duplicate effects, even if work executes twice. |
| GW-08 | Move a hot slot under writes, retries and stale routing | Preserve acknowledged history and application receipts. Check missing-session refusal. Record redirects, the longest write gap and any overlapping authority. |
| GW-09 | Generate the full shop response inside and outside the save transaction | Same state and response. Separate time holding the object from SQL, storage, serialization and transfer time. |
| GW-10 | Verify the snapshot contains the account, delete it, then restore that snapshot | Reject obsolete authority, reapply the deletion journal before serving and compare to a specified recovery point with declared exceptions. |
| GW-11 | Mix old and new servers, then roll back | Demonstrate compatible reads and writes or an explicit refusal before mutation. Record any required downtime. |
| GW-12 | Kill a server around a simulated payment and item grant | Reconcile provider event, receipt, debit and entitlement. Count one grant per valid purchase, including late retries and refunds. |

## How to compare systems

1. Reproduce the PostgreSQL baseline first. Request the original drivers, fixtures and raw logs.
   Start with the same four-second windows and the 500 ms deadline. Follow with sustained runs,
   aged saves, hot teams, constrained connections and a load-balanced path. Report each change separately.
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

## Coverage to build on

Fable's source review at `fd8bb878` identified these starting points. The tests below do not
establish the proposed end-to-end outcomes.

| Case | Existing evidence | Remaining check |
|---|---|---|
| GW-02 | `test_execute`, `test_u7` and Rust differential tests cover version conflicts | Race two clients and retry both after migration. |
| GW-03 | Single-owner ordering | Supply a chat type and verify the full retained sequence. |
| GW-04 | `test_baseline_move.py q2_lost_move` retries a lost reply at the old owner with the same client | Try the new owner and a fresh session with an application receipt. |
| GW-08 | `test_migrate` covers kills and balances. `bench/s1_move.py` measures read refusals. | Pause before durability and measure the longest gap between successful writes. |

The game team should retain the inputs and raw results behind the [scaling checklist](GAME_SCALING_LESSONS.md#checklist-before-we-call-a-game-scalable).
Separate direct tests from traffic through a load balancer.
