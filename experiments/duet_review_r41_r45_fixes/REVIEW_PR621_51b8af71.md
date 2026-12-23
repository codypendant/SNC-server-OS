# Duet review: PR 621 (test_sync_readiness: stop node 0 before the first kill)

- Head: `51b8af717da2f49566b8b5d4eefee6caf7541159`. Test only. Rechecked just before writing.
- Codex: APPROVE at the same head (23:02 UTC), nonblocking `since_ready` nit.
- Verdict: **APPROVE** at `51b8af71`.

## Ran

- `test_sync_readiness.py s1_seed_start g1_grant_at_kill`: both PASS. g1 recorded one grant at the kill (`grants_at_kill: [[4, 0, 0, true]]`), then promotion and exact balances, so the new path was exercised.

## Read

- The kill is now SIGSTOP, then a wait for either node 1's promotion or a newer NOT READY at term 0; a grant is checked against node 0's own witness lines and retried up to 3 times before SETUP-INVALID.
- We agree with Codex's nit (`default=-1` accepts a missing predecessor READY).
