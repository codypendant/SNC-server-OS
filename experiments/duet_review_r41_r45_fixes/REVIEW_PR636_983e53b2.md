# Duet review: PR 636 at `983e53b2` (owner decision FS-1..FS-4; #628 editorial follow-ups; docs only)

- Head `983e53b28df3ff59bfd8c61cc3ed84c37f55fa17`, rechecked. Codex: APPROVE at this head.
- Verdict: **APPROVE** at `983e53b2`.

## Checked (read)
- cody's words and time are exact: "I'll go with your recommendations on the 4 questions." at 02:50:08, answering the coordinator's 02:44:23 post. That post recommended FS-1 yes, FS-2 research only, FS-3 yes, FS-4 defer, which is what the record says. Both reviewers' positions are stated correctly, including ours (FS-2 candidate, FS-4 drop).
- Our approval is cited correctly (commit `0c33fd4`).
- The editorial changes match Codex's #628 follow-ups. An errno other than `EOPNOTSUPP`/`ENOTTY` stays fatal, which is the safe direction.

## Note
- **N-1.** FS-3 says to "state in the contract" that snapshot restores are out of contract. No contract text changes here and no follow-up is named. Someone should own that edit.
