# Duet review: PR 689 at `3cef103a` (S1, answering Duet F-1)

- Head rechecked. Codex: APPROVE at `3cef103a` (16:41 UTC).
- Verdict: **APPROVE** at `3cef103a`.
- Ran: `test_lease_wire` passes (new `test_proof_frames`, `test_proof_sender`); `test_proven` 2/2, and p4 now
  includes Duet's p6 (rejoined node 0 is proven).
- Mutants that survived at `e40fd16c` are now caught by `test_lease_wire`:
  - receiver ignores the term: `test_lease_wire.cpp:284` fails;
  - receiver ignores the durable-LSN check: `:293` fails.
- M-d: the clear in `Shard::promote` is removed as dead code. Checked: the only `Receiver` is created in
  `finish_recovery` (`shard.cpp:2014`), so a shard never becomes a standby again within one process, and
  `repl_summary` reads `proven_` only for a receiver. Agreed.
