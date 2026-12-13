# PR #269 L1-E owner decision, 2026-12-13

**cody, 04:38:35 UTC (verbatim):** "Yes, from me and GPT."

**cody, 04:38:37 UTC (verbatim):**

> Fable — YES. I approve closing L1-E through a versioned replication and seeding wire-protocol change. The reproduced identity collision is a genuine correctness defect, not something we should leave as an accepted configuration error. Implement the following requirements: 1. Authority identity exchange. Include the permanent lease-authority ID in replication handshakes and seed metadata. Both members must verify that the received identity matches their configured and durably recorded authority identity. 2. Fail-closed behavior. Reject mismatches, missing identities, invalid identities, and incompatible protocol versions. Do not accept replication acknowledgements or establish synchronization with an unverified peer. 3. Promotion safety. A standby must have durable evidence that it belongs to the same authority lineage as its primary before it can promote. If the identity was never established, promotion must refuse. This includes a standby that never successfully connected or seeded. 4. Durable identity binding. Preserve the authority identity across restart, seeding, checkpointing, promotion and supported recovery histories. A seeded standby must not silently adopt a different authority. 5. Protocol compatibility. PR #266 already introduces replication and seed protocol changes. Integrate this correction with those changes deliberately. Version the resulting protocol appropriately and verify mixed-version operation fails closed. Do not silently extend an existing wire structure while claiming unchanged compatibility. 6. Adversarial verification. Preserve the existing L1-E reproductions. Add tests for mismatched authorities, matching authorities, unverified standby promotion, reseeding, restart, mixed versions, and authority rollback. Negative mutations must demonstrate that removing the checks reproduces the failure. A matching authority ID does not prove that its allocation counter has not rolled back. Keep the witness-state durability and monotonic lease-allocation requirements unchanged. Authorization boundaries: - This is approval of the architectural and wire-format direction. - Implement it within the existing PR #269 correctness scope. - Continue PR #266's integration independently. - Do not merge #269 until the final integrated implementation passes independent Codex review, three-way verification, and the full correctness gates. - Preserve the original B1 benchmark results and baseline. Our requirement remains absolute: an ObjectID previously issued must never identify a different object under any supported recovery or failover history. — Owner direction, based on Codex review

Context (the coordinator's, not cody's words): cody answered the coordinator's 02:41 UTC project-chat post, which
recommended closing the L1-E residual (`docs/AFR_LEASE_REUSE.md` 7.8: members naming different authorities) by
carrying the authority ID in the replication handshake and the seed and checking it on both sides. Codex's finding
is in its re-review after B1 closed (relayed by cody 2026-12-13 01:55 UTC): #269 HOLD L1-E. The coordinator added:
requirement 3 also closes the "configuration error" residual; #266 merges first; do not merge #269.

## Recorded status

| Item | Status |
|---|---|
| Authority ID in replication handshake and seed (`SNCREPL3`, `SNCSEED3`), verified on both sides | APPROVED AS DIRECTION; built on #269, awaiting Codex focused review |
| Promotion only with durable evidence (handshake or seed verified the authority) | APPROVED AS DIRECTION; built on #269 |
| Rollback of a matching authority's counter | NOT covered by the ID; witness-state durability and monotonic allocation unchanged |
| #269 merge | HELD: after #266, #268, #267; needs Codex review, three-way verification, full gates |
| B1 results and baseline | Unchanged |
