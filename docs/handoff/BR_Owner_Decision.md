# Owner decision: backup and restore, BR-1..BR-5

- **Decided by:** cody, project chat, 2026-12-26 01:41:01 UTC
- **Recorded by:** Claude (Claude Code), 2026-12-26
- **Subject:** `docs/AFR_BACKUP_RESTORE.md` section 7 (merged as PROPOSED in #645, `9c6106a9`)

## What cody said (verbatim)

**"Yes."**, in reply to the coordinator's post of 00:52:09 UTC, which ended: "A yes from you records items 1, 2, 3 and
5, defers 4, and starts the refusals slice." The refusals slice (PL-6) is recorded with its own work, not here.

## What the post put to cody (the coordinator's words, not cody's)

| Item | Coordinator | Codex | Duet |
|---|---|---|---|
| BR-1 backup is a stopped whole-directory copy | Yes | Yes | Yes |
| BR-2 one declared restore procedure | Yes | Yes | Yes, with a suggestion |
| BR-3 scope: standalone node and static pair | Yes | Yes | Yes |
| BR-4 build a wrong-restore detector | Defer | Defer | Defer |
| BR-5 write it into operator docs, contract text and CI | Yes | Yes | Yes |

Reviewer sources: Codex, comment 8080573537 on PR #666 (recommendations at `9c6106a9`); Duet, commit `ed39c13`,
`experiments/duet_review_r41_r45_fixes/OWNER_DECISIONS_BR_PL6_20261226.md`. Recommendations only; cody's "Yes." decides.

Points the post carried, all folded into the procedure (`docs/BACKUP_RESTORE.md`):
- BR-1 (Codex): the final, stopped `rsync` pass uses both `--checksum` and `--delete`.
- BR-2 (Duet): delete `history` in the stage at backup time, so a copy made by the procedure cannot be put back
  without the fork; to be run before it is adopted. Run: `experiments/afr_backup_restore/stage_no_history.py`,
  S1-S4 3/3 identical (output file next to it). **Adopted** as backup step 4; restore step 4 keeps the delete for
  copies made before this record.
- BR-4 (Codex): any later detector must first show how it catches a rollback inside the same lease block, where
  `lease_hi` can still match.
- BR-5 (Codex): H2 stays an expected refusal, not evidence of a supported witness-HA restore. (Duet): the contract
  says in plain words that every other copy or put-back is out of contract and undetected.
- Codex's notes on #645 at `ec9263c`: refound stops every affected node and witness before scanning; a restored copy
  still pinned to the old authority needs `--rebind-authority OLD:NEW@F` on its first start against the new one.
  Duet's: step 1 names the command for a `--leases` node too.

## What is recorded

| Item | Status |
|---|---|
| BR-1 supported backup: an exact copy of a stopped node's whole data directory (the standby, in a pair, while in sync) into a dedicated stage; two-pass `rsync` only with `--checksum --delete` on the stopped pass; every copy of a running directory out of contract | **ACCEPTED** |
| BR-2 supported restore: authority checked or refounded first, one node, no `history` in the restored directory, start as primary, reseed the rest; any other put-back out of contract; no-reuse promised only under step 1 | **ACCEPTED** |
| BR-3 scope: standalone node or static pair; witness-HA groups and multi-group clusters out of contract | **ACCEPTED** |
| BR-4 undeclared put-back detector | **DEFERRED**; AFR-R-55 stays open for undeclared put-backs |
| BR-5 operator procedure, contract text, CI test | **ACCEPTED**; done in the PR that files this record |

Nothing here changes engine code, the wire, or any storage format.
