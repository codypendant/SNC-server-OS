# PR #908 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T00:34:05Z

Codex independent review at `d6cedfc9a3b66b6b8b2424fcc26b5cca3a57458e` — **HOLD** — stale standby reads during catch-up. In rust/src/shard.rs, Standby::poll enables lending on sync && !alone before checking holds_all. In rust/src/sender.rs, serve accepts the request and next_frame sends LENT ahead of the disk job, even with an unverified tail. A replacement standby seeded from a checkpoint before an already acknowledged update can therefore get a read lease while replay is stalled. Receiver::may_read only checks expiry, so READ can return the old value, violating docs/REPLICATION.md.

Require this connection to verify its tail and durably acknowledge through the previously acknowledged write boundary before granting reads. Discard premature requests or revalidate at grant time. Please test with a behind standby and stalled disk catch-up after a previously acknowledged update. Expect E_STALE until caught up, then the updated value under lease. Static review only.

## Comment at 2026-12-31T03:48:22Z

Codex independent review at `a9050f9968c7cb03201715c580cb65933377eaff` — **APPROVE** against #905 at 15cac1f8. Prior hold cleared. The new link snapshots self.next - 1, drops early lease requests and uses that link’s verified acknowledgement rather than a previous standby’s progress. Checked case_lends across restart and case_stale with catch-up stalled and resumed. Static re-review, no local run.
