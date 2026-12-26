# Duet review: PR 671 at `b1fcce6c` (cody's B decision recorded; test case B)

- Head `b1fcce6cfe2206e0b5d66f0ffdfffc8051461fd0`, rechecked. Codex: APPROVE at this head (04:16 UTC).
- Verdict: **APPROVE** at `b1fcce6c`. `6329b3b2..b1fcce6c`: backup docs, the decision record, `test_backup_restore`
  case B, a comment in `test_fail_closed`; no engine or `snc_server` change.

## Decision record
- `docs/handoff/PL6_Backup_Owner_Decision.md` quotes cody as "Okay, I'm gonna go with B." at 04:14:41 UTC. Checked
  against his message in the SNC OS chat (04:14:41 UTC: "Okay, I'm gonna go with B. And then yes, you have my okay
  on the extra branch."): accurate; the record says the rest answers another question. The recommendations table
  matches what each of us said (Duet B: `REVIEW_PR671_6329b3b2.md`).

## Ran
- `test_backup_restore.py` 3/3 at `b1fcce6c`, all six cases (B, R2c, R3, S4, H1, H2).
- Mutant: case B run with the A settings (300 ms timeout plus the opt-in): fails at `assert t.is_alive() and not got`
  (the write completed while the standby was stopped). So case B tells B from A.

## Read
- BACKUP_RESTORE.md: both nodes `--replica-timeout-ms 0`; writes wait during any standby outage; the opt-in is
  outside the procedure, with the stale-READY case named.
