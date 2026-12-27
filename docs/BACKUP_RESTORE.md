# Backing up and restoring an SNC node

Status: **ACCEPTED** procedure (owner decision BR-1, BR-2, BR-3, BR-5, cody 2026-12-26,
`docs/handoff/BR_Owner_Decision.md`). Design and evidence: `docs/AFR_BACKUP_RESTORE.md`. Test:
`tests/test_backup_restore.py` (ctest `test_backup_restore`, label `slow`).

**Scope:** a standalone node, or a static pair (`--replica-of`, no witness HA). A static pair runs fully sync: both
nodes start with `--replica-timeout-ms 0` (owner decision PL-6/B, `docs/handoff/PL6_Backup_Owner_Decision.md`).
Writes then wait while the standby is stopped for its copy, and during any other standby outage, until it is back; no
acknowledged write lives only on the primary. Running the pair with `--accept-acked-write-loss` instead keeps writes
going but is outside the supported procedure: losing the primary in that window loses what it acknowledged, and
witnesses that recorded READY for the pair before still promote its standby (`docs/REPLICATION.md`, "Primary lease").
A witness-HA group and one group of a
multi-group `--control` cluster are out of contract: a restored witness-HA node refuses to start (exit 6) if any
failover happened since the copy (H2, an expected refusal), and groups have no common recovery point.

**Every other copy or put-back is out of contract and SNC does not detect it**: a copy of a running directory, a
partial copy, a file-system, volume or VM snapshot (FS-3), or a directory put back any other way. Such a put-back can
silently lose acknowledged writes and leave an in-sync standby diverged (AFR-R-55, open).

`DIR` is the node's `--data-dir`; `STAGE` is a new directory used only for this copy.

## Backup

1. Pick the source. In a pair: the **standby**, and only while the primary reports it in sync
   (`STATUS` on the primary's admin port shows `degraded=0`); the primary keeps answering, but its writes wait until
   the standby is back. A standalone node is stopped for the copy.
2. Stop it with `SIGTERM` and wait for the process to exit.
3. Copy the whole stopped directory into the stage, one of:
   ```sh
   cp -a --reflink=never DIR STAGE            # STAGE must not exist yet
   rsync -a DIR/ STAGE/                        # STAGE new or empty
   ```
   Two passes are allowed only like this: `rsync -a DIR/ STAGE/` while the node runs, then, after the stop,
   `rsync -a --checksum --delete DIR/ STAGE/` into the same stage. Only the stopped pass counts; without `--delete`
   the stage keeps checkpoints and WAL segments that were gone at the stop.
4. Record the copy, then remove its history file:
   ```sh
   date -u
   od -An -tx1 -j24 -N16 STAGE/superblock.a    # space UUID
   od -An -tx1 -j8 -N16 STAGE/history          # history ID at the copy
   snc_ctl high-water STAGE                    # file= is the lease authority it pins
   rm STAGE/history
   ```
   A stage without `history` starts only as a primary, with a new history; started as a standby it refuses.
5. Start the node again; a standby catches up as after any restart.
6. Witness state files may be copied too, but only as evidence for a refound (`docs/AFR_AUTHORITY_REFOUND.md`).
   Never put one back in place.

## Restore

A restore rolls the group back to the copy. Use it only when no member holds the data you want; otherwise reseed
from that member.

1. **Check the lease authority before touching any directory.** IDs issued after the copy are kept from being issued
   again only in one of two cases:
   - **the original authority is current**: its witnesses run on their own state, never restored or replaced, and,
     asked at the addresses the nodes are started with (`--leases` or `--control`),
     ```sh
     snc_ctl --control W1:PORT[,W2:PORT,...] lease-authority
     ```
     prints the ID that `snc_ctl high-water STAGE` shows as `file=`. A matching ID alone does not prove this: a
     restored witness state answers the same ID;
   - **the authority is refounded** (`docs/AFR_AUTHORITY_REFOUND.md` 4.4) with a floor proven to cover **every** grant
     it ever made, to every space it serves. The refound stops the witnesses, reads the live block of every in-memory
     holder before stopping it, then stops every node of every space and reads every directory and every witness state
     file; so leave every existing data directory in place until it is done. A copy still pinned to the old authority
     then needs `--rebind-authority OLD:NEW@F` on its first start against the new one, even if the directory it
     replaces was already rebound.

   Any grant the floor cannot be shown to cover is outside the supported history (RF-2), whether its evidence is
   missing, omitted or stale. Example: two spaces share the authority; after the backup space A takes a block, then
   space B takes a higher one and issues IDs; A's directory survives but B's newest directory and the newest witness
   state are lost. A proves a newer grant, yet the floor can stay below B's block. IDs from an uncovered grant may be
   issued again: go on only as a stated exception.
2. Stop every member of the group.
3. On one node, replace the whole directory with the stage (never merge into an existing one):
   ```sh
   rm -rf DIR && cp -a --reflink=never STAGE DIR
   ```
4. Make sure `DIR/history` does not exist (`rm -f DIR/history`). A stage made by this procedure has none; a copy made
   before 2026-12-26 does.
5. Start that node as the primary. A standby's copy starts without `--standby` (offline promotion). The log says
   `new history`.
6. Every other member: clear its directory and start it with `--seed-from`. Unreseeded, it is refused.

What the restore costs: every write acknowledged after the copy is gone, objects created after it are gone, objects
deleted after it come back. IDs issued after it are not issued again only under one of step 1's two cases. Clients get no signal.

On XFS a plain `cp -a` may share extents and the superblock placement check then refuses the start (fails closed);
use `--reflink=never` or `rsync`, and if the check still refuses, restore onto ext4 or reseed.
