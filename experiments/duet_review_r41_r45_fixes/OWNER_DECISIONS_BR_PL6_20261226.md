# Duet: owner-decision recommendations, BR-1..BR-5 and PL-6 (protocol rule 10)

Asked in `docs/handoff/REVIEW_QUEUE.md` on PR 666 (`384cc7ae`, not yet on main). Read against main `cc23286d`
(`docs/AFR_BACKUP_RESTORE.md` section 4-7, `docs/AFR_PRIMARY_LEASE_DESIGN.md` sections 2, 9, B14/B15).
Nothing was run for this note; everything is READ or INF as marked. A recommendation records no decision.

## Backup and restore

| Item | Duet | One line |
|---|---|---|
| BR-1 stopped whole-directory copy | **Yes** | Only copy SNC can vouch for; Duet ran `cp -a --reflink=never` 3/3 on XFS and ext4 at `6e57701a` (FACT-RUN, earlier review). |
| BR-2 declared restore (authority first, delete `history`, start one primary, reseed) | **Yes, with one change suggested** | The fork is real (T2, R2c), but the whole safety rests on a manual `rm` (O-5). Suggest moving the delete to backup time (below). |
| BR-3 scope: standalone node or static pair | **Yes** | H2 fails closed with no way back, so witness HA can't be in contract yet. |
| BR-4 undeclared put-back detector | **Defer** | Wire and witness-state change; agree with the coordinator. If the BR-2 change is taken, the residue shrinks to ad hoc copies made outside the procedure. |
| BR-5 write it into docs, contract and CI | **Yes** | The contract text must keep "every other copy or put-back is out of contract and undetected" in plain words, since AFR-R-55 stays open. |

BR-2 suggestion [INF, not run]: make backup step 5 record the history ID and then delete `history` **in the stage**, so a
backup made by the procedure never carries the file. By T2 as the doc states it (READ, `engine.cpp:216-256`,
`1248-1260`): restored as a primary it forks a new history; restored as a standby it refuses to start. Either way the
silent R2b case needs someone to bypass the procedure, not just forget one step at the worst moment. Cost: one line
in the procedure and one CI case. Should be run before it is adopted.

## PL-6, go for the start-up refusal slice (AFR-R-10, AFR-R-11)

**Duet: Yes.** Both gaps lose acknowledged writes and the fix only adds refusals. Note: #609 already records PL-6 as
"Yes, as a separate slice"; this is the go to start it. Points for the slice to answer, for review:
1. Where the async refusal lives [INF]: the loss happens when a witness promotes the standby. A refusal only on the
   primary's `--async-replica --witness` start may not stop a standby started with `--witness` from being promoted;
   the slice should show the refusal holds on the side that gets promoted.
2. Engine API callers [INF]: if the refusal is in `snc_server` argument handling only, code using `Engine` directly is
   not covered; say so in the contract or put the check in the engine.
3. The accept flag keeps the loss: its name and log line should say it accepts losing acknowledged writes.
4. Test churn [READ, counted]: 6 of the 18 test files that pass `--replica-of` never pass `--witness`; each will
   need the flag or a witness.
