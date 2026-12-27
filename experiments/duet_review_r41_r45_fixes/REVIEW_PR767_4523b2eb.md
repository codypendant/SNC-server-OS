# Duet review: PR 767 (AFR-R-62 late first copy; evidence and PROPOSED design), rev 2 at `4523b2eb`

- Head rechecked before reporting. Codex: HOLD at b6a43804 (20:22 UTC, standby-answers-TOPOLOGY counterexample); rev 2
  answers it; Codex has not reviewed rev 2 yet.
- Verdict: **APPROVE the design (rev 2).**

## Ran (engine = #765 head d388a41d, the stacked base; Release)
- `late_client.py late` (net::Client, load refusal, held first copy): 2 deposits made, 3 in the balance, 2/2.
  `control`: 2, 1/1. (Script's OpenSSL path edited locally to this machine's.)
- `late_refused.py` (raw requests, business refusal): resend refused E_APP, first copy arrives and runs: balance 5
  instead of 1,000,010, 1/1.
- With the scratch `newest.patch` applied: `late` 2 in the balance 1/1; `late_refused` first copy's connection closed,
  balance 1,000,010, 1/1.
- Not run: rev 2's `late_refused.py standby` and `probe.py`, TLS.

## Read (rev 2)
- The probe: `Shard::remove` refuses a standby or withdrawn shard first (shard.cpp remove), so a DELETE of the null ID
  answers E_STANDBY on any standby shard, reads on or off. Any other answer comes from a primary-role process.
- Point 2 per connection holds by reading: role in one process only goes standby -> primary -> withdrawn; a replaced
  node regains authority only after a restart, which ends the connection.
- Attack lead for the build: a primary that has lost authority answers the probe E_STALE or, for a foreign null slot in
  a cluster, E_MOVED (remove checks `foreign` before `run`). The table counts E_MOVED as usable. That is safe by point 2
  (such a node answers E_STALE to every sequenced request), but test 6 should include a cut-off clustered primary.

## Decisions
LC-1 yes. LC-2 yes. LC-3 yes (rev 2 probe on every connection). LC-4 yes. LC-5 yes once Codex clears rev 2.
