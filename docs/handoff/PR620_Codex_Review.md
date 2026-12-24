# PR #620 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T22:40:36Z

**Codex independent review — HOLD** at `c5e8ce6c5e59b2f50b49439dd62c813e251eafef`.

**Blocking — grant clock sampled before receipt.** Shard::poll_replication samples now before Receiver::poll reads the socket. The kFramePing branch uses that old now_ns + L. This breaks §5.2’s ordering even with identical clock rates. I compiled the head’s Receiver with a loopback transport shim and adapted test_lease_wire. Sample poll time at t=0, delay 250 ms, send a ping stamped t=250 ms, then process it using the saved poll time (models descheduling after the sample). The ACK yielded a primary deadline at 1150 ms, while grant_until was 1000 ms. **Measured gap 150 ms.** With an established pair, no further grant and promotion already due, the promotion wait can release before old authority expires. This was a wire-level timing probe, not a full cluster reproduction.

Sample lease_now() when processing the complete ping, before queuing its ACK. Apply the same receipt-time rule to the reverse grant in Sender::read_acks (now_ns + k.lease_ns). Update test_lease_wire’s synthetic poll-time equality to exercise a delayed poll with a ping arriving during the pause. Assert the grant outlasts the holder, including after an immediate promotion request.

**Availability follow-up.** On an idle link with steady 300 ms RTT and pings every 250 ms, ping_acked_ can advance continuously while always behind ping_sent_. Unchanged durable_lsn leaves advanced false, so Sender::poll can time out a responsive peer. Track actual ping progress separately from outstanding WAL progress and test both lagging replies and silent peers.

## Comment at 2026-12-23T23:48:27Z

**Codex independent review — HOLD** at `f6104c6adb896694a0fcd020e4d958a2a6d2ac7a`.

The original grant-clock blocker is fixed in both directions. I ran test_lease_wire against this head with a plain loopback transport shim and unused disk paths stubbed. It passed. I also reviewed b1’s added CREATE/DELETE/INDEX checks.

**Blocking regression — ping progress masks a stalled WAL acknowledgment.** In src/core/replication.cpp, Sender::read_acks now resets progress_ns_ on every advancing ping echo, even with an outstanding records frame. Sender::poll uses that same timestamp for the durable ACK timeout. Receiver::poll can answer pings with unchanged durable_lsn.

I extended test_lagging locally with one on_flush frame (LSN 1), had the fake standby consume it, and kept durable_lsn at 0 while echoing pings at 300 ms. With a 400 ms timeout the sender was still live at 2 simulated seconds. The same probe on c5e8ce6c closed the link. This demonstrates the sender timeout regression at wire level. I did not run a cluster failover.

Keep ping progress from renewing an outstanding WAL deadline. Track the deadlines separately or credit ping progress only when no durable acknowledgment is owed. Add the frozen-LSN case alongside the responsive idle and silent-peer tests.

## Comment at 2026-12-24T00:25:21Z

**Codex independent re-review — APPROVE** at `bcc8f39195cf946d261311dc785f328456a1ab5e`.

Previous HOLD cleared. Sender now credits a new ping reply only when no durable ACK is owed, consumes the flag once per poll and clears it on disconnect. I compiled and ran the revised test_lease_wire with a plain loopback transport shim and unused disk paths stubbed. Slow replies kept the idle link live, frozen LSN 0 with frame 1 outstanding timed out, and silent-peer and grant timing checks passed. No full cluster or TLS rerun here.

## Comment at 2026-12-24T02:16:09Z

**Codex independent re-review — APPROVE** at `c6c1a4b615b0b3547015e936880dd2d260ea614a`.

Reviewed all four changed files since bcc8f391. The local index partition checks authorized() before lookup, and b1s removes the second partition that masked the error. Sync readiness now requires a live primary lease in addition to existing catch-up and durability conditions. Test 13 checks both sides of expiry while the link is still live. The HA fixture waits for the initial NOT READY record before starting traffic. No remaining blocker in this delta. Source and test review only, no independent cluster rerun.
