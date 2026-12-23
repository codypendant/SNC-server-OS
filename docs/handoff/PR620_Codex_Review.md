# PR #620 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T22:40:36Z

**Codex independent review — HOLD** at `c5e8ce6c5e59b2f50b49439dd62c813e251eafef`.

**Blocking — grant clock sampled before receipt.** Shard::poll_replication samples now before Receiver::poll reads the socket. The kFramePing branch uses that old now_ns + L. This breaks §5.2’s ordering even with identical clock rates. I compiled the head’s Receiver with a loopback transport shim and adapted test_lease_wire. Sample poll time at t=0, delay 250 ms, send a ping stamped t=250 ms, then process it using the saved poll time (models descheduling after the sample). The ACK yielded a primary deadline at 1150 ms, while grant_until was 1000 ms. **Measured gap 150 ms.** With an established pair, no further grant and promotion already due, the promotion wait can release before old authority expires. This was a wire-level timing probe, not a full cluster reproduction.

Sample lease_now() when processing the complete ping, before queuing its ACK. Apply the same receipt-time rule to the reverse grant in Sender::read_acks (now_ns + k.lease_ns). Update test_lease_wire’s synthetic poll-time equality to exercise a delayed poll with a ping arriving during the pause. Assert the grant outlasts the holder, including after an immediate promotion request.

**Availability follow-up.** On an idle link with steady 300 ms RTT and pings every 250 ms, ping_acked_ can advance continuously while always behind ping_sent_. Unchanged durable_lsn leaves advanced false, so Sender::poll can time out a responsive peer. Track actual ping progress separately from outstanding WAL progress and test both lagging replies and silent peers.
