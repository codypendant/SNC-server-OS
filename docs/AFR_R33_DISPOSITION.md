# AFR-R-33 disposition: torn atomic group, standby divergence

Status: PROPOSED, revision 3 (section 5 corrected for Codex findings R33-A and R33-B; the evidence in sections 2-4 and 5a is unchanged).
Nothing here changes C++ code, the WAL format, the replication protocol or any contract. The C++ engine stays pinned for Track B B1.
Owner: Claude (AFR lane), for the coordinator's combined disposition. Date: 2026-12-11.
Code read and run: `main` at `0948576`.

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: **FACT** (ran it, or read it in the code at the cited line),
**EXT** (an outside primary source), **INF** (inferred from code, not run), **HYP** (untested idea).

## 1. Disposition

| Field | Value |
|---|---|
| Ruling | **DEFECT**, confirmed end to end (it was primary-side only before) |
| Severity | **Integrity, high.** After a promotion, a client can see money that never existed (a credit without its debit), and lose a later write that the sync standby acknowledged. Neither process logs anything. |
| Trigger | A crash tears a flush between the records of one `kRecGroupNext` group, at a 512-byte sector boundary. Then a standby catches up from disk across that LSN. Groups are same-shard transfers, and sequenced (session) mutations. |
| Affected guarantees | G-06 (atomic unit = one op on one owner), G-15 (log identity). Also G-14(b) (acknowledged writes survive), on the promoted node. |
| Root cause | `scan_stream` and `read_stream_range` disagree about which records exist. Recovery drops an incomplete group, but still counts its LSNs in `last_lsn`/`last_crc`. The disk catch-up reader delivers records one by one, with no group rule. |
| Fixable in the WAL format as built? | **The WAL format, yes; the wire and on-disk state, no.** No record or segment byte changes, and no LSN is reused. But a fail-closed rejoin rule that survives checkpoint reclamation (Codex R33-B) needs a durable history identity: a 16-byte `Hello` field, a seed-reply field and a new `DIR/history` file. Those need cody's explicit yes (section 8). |
| Contract decision needed? | **Yes:** approval of the wire and on-disk additions, plus timing against the B1 pin (section 8). No R2′ or R9 rule changes (INF). It is independent of AFR-D-02. |
| Lane | AFR-S-1 (fail closed, never reuse an LSN), next to AFR-R-01..03 |

## 2. What was run (FACT)

`experiments/afr_r33_torn_group/standby_divergence.py` drives real `snc_server` processes. There is one shard, a primary P
(sync, `--replica-timeout-ms 300`, no witness) and a standby S. Output: `standby_output.txt` (3 of 3 full runs gave
identical results, and the `sync` variant gave the same result 5 more times on its own).

1. Accounts a, b and c start at 1000 each, and S acknowledges them. S stops.
2. P runs a deposit to c and a transfer a→b of 5, pipelined in one write so they share one flush. The flush holds
   LSN 4 (c), LSN 5 (b's credit, flag `kRecGroupNext`) and LSN 6 (a's debit). LSN 6 starts at byte 16896, a 512-byte
   boundary.
3. P stops. The sectors from LSN 6 to the end of its 4 KiB block are zeroed. This models a power cut in which those
   sectors never reached the media. The tear is **injected**: no real power cut was run, because the container has no
   device-mapper. Under a real tear the flush would not have completed, so the transfer would not have been acknowledged.
   In the run it had been acknowledged before the injection.
4. P restarts and recovers a=1000, b=1000 (the group is dropped, which is correct). Its WAL still holds LSN 5, and its
   next LSN is 6.
5. S restarts on its old directory and catches up from P's disk.

| Variant | P serves (a, b) | S promoted in place | S restarted from its own disk | Failback: P as S's standby, then promoted |
|---|---|---|---|---|
| `alone`: no write after the tear | 1000, 1000 | **1000, 1005** | 1000, 1000 | not run |
| `later`: P deposits 1 to b before S rejoins | 1000, 1001 | **1000, 1005** | **1000, 1005** | accepted silently; serves 1000, 1001 |
| `sync`: P deposits 1 to b with S live and in sync | 1000, 1001 | **1000, 1005** | **1000, 1005** | accepted silently; serves 1000, 1001 |
| `heal`: like `sync`, plus a second deposit to b | 1000, 1002 | 1000, 1002 | 1000, 1002 | not checked |

In every variant P logged nothing about divergence, and in neither failback did S log anything.
In `sync`, LSN 6 (the deposit) was on S's disk at the moment P answered the client.

**Confirmed (FACT):** the standby receives and applies half a transfer. Its state differs from the primary's recovered state.
A promotion serves the difference to clients, and money is created (2005 against 2000). In the `later`/`sync` variants the
divergence is durable on S, and it survives a failback in both directions, because the tail check passes.

## 3. The five questions

**Q1. Does a real standby receive and apply the incomplete group?** Yes (FACT, all four variants). The reader hands over LSN 5
(`storage.cpp:472-476`). A frame is cut only after a record without the flag (`replication.cpp:182`). The last frame is
pushed anyway, even when it ends inside a group (`replication.cpp:185`, variant `alone`). The receiver applies each record of
the frame (`replication.cpp:753`, `shard.cpp:2189`).

**Q2. Does the standby's state differ from the recovered primary's?** Yes (FACT). S holds b's credit and P does not.
- In `later`/`sync`, S's own WAL has LSN 5 (flag) directly followed by P's unrelated LSN 6. S's recovery reads them as one
  complete group, so the half transfer becomes durable on S.
- In `alone`, S's recovery drops LSN 5 again. S's in-memory state and its on-disk state then disagree.

**Q3. Can a promotion expose it to clients?** Yes (FACT). In-place promotion (SIGUSR1) and a restart as primary both serve
b = 1005. They also lose the acknowledged deposit (Q4).

**Q4. Does the wrong LSN boundary affect acknowledgements, catch-up, reconciliation or future WAL writes?**
- *Acknowledgements (FACT).* In `sync`, P acknowledged the deposit only after S held LSN 6 durably. S then skipped LSN 6
  under the version rule (`shard.cpp:1792`), because P's deposit image of b and S's credit image of b carry the same version.
  A write that P acknowledged at sync durability is missing after failover: G-14(b) is violated on the promoted node.
  The torn op itself was never acknowledged under a real tear (INF: the flush did not complete).
- *Catch-up (FACT).* Disk catch-up across a dropped group succeeds when it should not. Seeding is not affected (INF): a seed
  serves a checkpoint whose start is the WAL's next LSN (`shard.cpp:2319`), which is beyond the hole, and `seed.cpp` reads no
  WAL. In-memory shipping is not affected either (INF): after a restart memory is empty, so only the disk path reaches LSN 5.
- *Reconciliation (FACT and INF).* The handshake's divergence check compares one tail record's CRC (`replication.cpp:418-436`).
  It passed in both failbacks, because LSN 6 has the same bytes on both nodes. Recovery also sets `tail_crc` from the
  *dropped* record (`engine.cpp:1129`, from `storage.cpp:414-415`). So a node whose tail is a dropped group claims to hold it.
  INF: if P rejoins a primary that received the whole group live, the check matches on LSN 5, and P is then sent only the
  debit, which is the mirror-image divergence.
- *Future WAL writes (FACT).* P continues at LSN 6 in a new segment. Its own history stays self-consistent: every recovery
  drops LSN 5. The hole is permanent below P's next LSN until a checkpoint passes it.
- *Self-healing (FACT, variant `heal`).* WAL records are full post-images, so P's next write to b overwrites S's copy and the
  object converges. The exposure window per object therefore lasts until that object is next written. A promotion inside the
  window makes the divergence permanent.
- *Sessions (INF, not run).* A sequenced mutation logs its session record with the flag, ahead of the op (`shard.cpp:1241`,
  `shard.cpp:700-703`). If a tear lands between them, the standby holds a session saying "applied, OK" without the op.
  After promotion, the client's resend would be answered "replayed" for a write that never happened. This is the same root
  cause, and the correction in section 5 covers it.

**Q5. Fixable in the existing WAL format, or does it need a contract decision?** It is fixable in the format as built,
with no wire change. The fix must not rewind the next LSN to the start of the dropped group (section 4), because that reuses
an LSN that may already have been shipped. AFR-S-1 and AFR-R-03 rule that out.

## 4. Prior art (EXT) and why the rewind is rejected

- **PostgreSQL** hit the same defect class. After a crash, WAL writing "would happily resume at the point where the broken
  record started, overwriting that record ... but any standby or backup may have already received a copy", and standbys
  stopped following. The fix kept the partial record and wrote a new record type marking the lost continuation, so that
  replicas skip it. That is a format change, and it requires upgrading standbys first.
  ([commit 1df0a91, 2021-09-29](https://www.postgresql.org/message-id/E1mVal3-0006s7-Po@gemulon.postgresql.org))
- **SQLite's WAL** only exposes frames up to a valid commit frame. Validity is chained through salts and cumulative checksums,
  so stale frames after a reset fail the check.
  ([WAL format, sections 4.1 and 4.5](https://www.sqlite.org/fileformat2.html))

Lesson (INF): validity is decided per commit unit, and that unit must be the same for the recovery reader and the shipping
reader. Overwriting from the start of the broken unit is what broke PostgreSQL's standbys. SNC has no chained checksum and no
marker record. A rewind would therefore rely on the single tail-CRC check to tell an old LSN 5 from a new one, and that is
exactly what AFR-R-03 forbids. So SNC should not rewind. It should **retire the dropped LSNs and fail closed for every reader
that would need them**. That costs a standby reseed in a rare case, and it changes no format.

## 5. Recommended correction (design only, not implemented)

**Revision history.**
- **Rev 1** set the replication tail when `applied_lsn == last_lsn`.
- **Rev 2** (Codex R33-A, after the first re-review) gated continuity on the recorded hole set `H`, instead of on agreement
  about the tail record.
- **Rev 3** (Codex R33-B, after the final-head re-review, 2026-12-11) addresses this: rev 2 released its gate once a checkpoint
  passed the hole. At that point the hole's evidence has been reclaimed, and nothing distinguishes an unreseeded standby that
  still holds the divergent history. Section 5b reproduces exactly that on today's engine. Rev 2's own refusal would have made
  it more likely, not less: a refused standby is marked lost, a lost standby retains no WAL (`replication.h:135`), and so the
  next checkpoint reclaims the hole.

Rev 3 keeps rev 2's readers (rules 1 and 2). It replaces the gate (rev 2 rules 3 to 5) with a **durable history identity**,
which a standby can obtain only by a verified reseed.

One recommendation: **retire, fence, and fork the history.**

1. **One group rule, two readers.** Unchanged. Factor out the record-and-group cursor from `scan_stream` and use it in
   `read_stream_range` too. A group's records are released only when its closing record is read. A group cut off by a torn
   tail or a segment end is discarded. Any catch-up range, full or partial, that touches a discarded LSN returns false
   (`storage.cpp:472`, `:480`), and the sender takes its existing fail-closed path ("needs WAL records no longer on disk:
   reseed it", `replication.cpp:284-291`).
2. **Record the discarded LSNs.** Unchanged. `StreamScan` gains `holes`, covering every retained segment. `next_lsn` is
   unchanged, so no LSN is reused (AFR-S-1, R-03).
3. **History identity.** Each data directory holds a history ID: 16 random bytes in a new file `DIR/history`, with a CRC, kept
   next to `DIR/role` and written the same way (tmp, fsync, rename, directory fsync).
   - Recovery **forks** the history whenever it finds a hole it has not already forked for. It writes a fresh random ID, plus
     the fork LSN (the lowest hole LSN) per stream.
   - The fork is made durable **before** the node accepts a client op, writes WAL, or answers or opens a replication link.
   - A crash before the write leaves the hole on disk, so the next recovery forks again. That is idempotent, because nobody
     ever saw the first ID.
   - A hole whose fork LSN is already recorded does not fork again. So restarts do not keep forcing reseeds.
4. **Compared at every handshake.** The primary's `Hello` carries its history ID. A standby whose ID differs refuses, with a
   new status ("another history: reseed this standby"), and the primary marks it lost.
   - Tail LSN and CRC are compared only between two nodes on the same history. That is today's check, and it still catches an
     ordinary divergence.
   - Nothing about a checkpoint, a reclamation or a restart releases the refusal. An old-history standby can never rejoin
     without a reseed.
5. **Obtained only by reseed.** The seed reply carries the history ID. A seeded standby writes `DIR/history` before its
   standby role becomes durable.
   - The primary seeds only from a checkpoint whose start is above its fork LSN. An older checkpoint would need catch-up
     across the hole, which rule 1 refuses.
   - One exception, for the cases where reseeding is pointless: a standby whose directory is **empty** (no WAL, no checkpoint,
     no history file) adopts the primary's ID at its first handshake. An empty directory holds no history to contradict, and
     today's empty standbys catch up from LSN 1 (FACT: S in every variant).
6. **Promotion and failback.** A promoted standby keeps its ID; the history continues. An old primary whose own recovery
   discarded a group has forked, so it refuses the new primary's `Hello` and reseeds. An old primary that discarded nothing
   keeps the shared ID, and today's checks apply to it.
7. **Migration, enforced.** On the fixed binary's first start, a primary with no `DIR/history` writes a fresh ID. A
   non-empty standby with no `DIR/history` refuses to start as a standby. So every existing standby reseeds once, including
   any that an older binary contaminated across a hole, even after the primary's hole records are gone. This replaces rev 2's
   operator rule, which could be bypassed.
8. **No other consumer changes.** Live shipping, checkpoints and recovery of a directory with no holes are unchanged.

### What this touches (plainly)

- **Wire format:** `Hello` grows by 16 bytes. The seed reply carries the ID. Old and new binaries must refuse each other,
  through a magic or version bump, and must not misparse each other.
- **On-disk state:** a new file, `DIR/history`. WAL records, segments, checkpoints and the superblock are unchanged.
  - The ID is kept out of the superblock on purpose. A rollback to the older A/B copy (AFR-R-23, open) would bring back the
    old ID and readmit an old-history standby.
  - A single-copy file whose CRC fails cannot be read silently as older. A damaged or missing file on a non-empty directory
    fails closed. A primary forks, so its standbys reseed; a standby refuses to start.
- **Frozen contracts (INF, from `docs/AFR_001_PROTOCOL_ACCEPTANCE_R2P_R9.md`):** no R2′ or R9 rule changes. A refused
  standby is simply not positioned (R2′ rule 2), and it leaves S before reseeding (rule 3, existing path). "Group and stream
  identity" is a TEXT ONLY item under R6.3′, and a history ID is a form of stream identity, so Codex should confirm there is
  no conflict.
- **Needs cody's explicit yes:** under the standing rule, any wire or on-disk format change does.

### Prior art (EXT)

- **PostgreSQL** creates a new **timeline** "whenever an archive recovery completes ... to identify the series of WAL records
  generated after that recovery". Each timeline has a history file recording where it branched.
  ([docs 24.3.5](https://www.postgresql.org/docs/9.4/continuous-archiving.html))
- **Oracle** opens a database after incomplete recovery with RESETLOGS, which starts a new **incarnation**. A physical standby
  must then be flashed back to before the RESETLOGS point, "if Flashback Database is not enabled, you need to re-create the
  standby database". ([Data Guard 19c, 15.3](https://docs.oracle.com/en/database/oracle/oracle-database/19/sbydb/examples-of-using-oracle-data-guard.html))

Taken (INF): discarding a history suffix starts a new, named history, and a replica on the old one cannot continue without an
explicit rewind or a rebuild. SNC has no rewind (no `pg_rewind` or flashback), so a rebuild is the reseed.
- **Not taken:** a timeline history file with switchpoints. That would let a standby whose position is below the fork stay
  connected, but here its catch-up would have to cross the hole, which rule 1 refuses. So the extra structure buys nothing in
  C++.
- **For Rust (INF):** the same role should fall to D-06's term history, extended with each term's end LSN (switchpoint).
  Owner direction 4.2 already makes a restarted primary serve only under a new term. Building a second, separate history
  identity there is not recommended.

### Trying to break rev 3

| Attack | Result |
|---|---|
| Codex's sequence: refuse, checkpoint past the hole, reclaim, restart, the unreseeded standby returns | Its ID is the pre-fork one, so it is refused at `Hello` (rule 4); disk state is irrelevant |
| Crash between finding the hole and writing `DIR/history` | The hole is still on disk, so the next recovery forks again; no ID was ever exposed |
| Crash after the fork, before any write | The fork LSN is recorded, so there is no second fork; standbys already seeded with the ID stay valid |
| Both nodes fork independently | The IDs are random, so they differ and each refuses the other (2^-128 collision) |
| Seed from a checkpoint older than the fork | Refused by the seed rule (rule 5); if forced, rule 1 refuses the catch-up across the hole |
| Superblock rollback (R-23) | Does not touch `DIR/history` |
| `DIR/history` lost or damaged | Fails closed (see above) |
| Contaminated standby from the old binary | It has no `DIR/history` and is not empty, so it is refused (rule 7) |
| Empty-directory adoption abused | Only an empty directory adopts, and it has nothing to contradict |
| Standby tears its own flush mid-frame | Its recovery forks its ID, so the primary's `Hello` is refused and it reseeds (rev 2's standby-side gate, now durable) |
| Operator copies another node's `DIR/history` | Outside the fault model; recorded as an operator-integrity assumption |
| A plain torn tail with no group (LSN reuse, AFR-R-03) | **Not covered:** rev 3 forks only on a discarded group. Whether a fork should also follow any discarded tail belongs to AFR-S-1 and R-03, not to this ruling. UNRESOLVED |

Cost: every standby of a node that discarded a group, and every standby once at migration, is reseeded. A sync primary runs
degraded, under its witness grant, until that finishes.

## 5a. Case 3 on the current engine (FACT)

Variant `reconnect` (`standby_output_case3.txt`, 3 of 3 runs identical) runs as `later`, then restarts S once more. S
reconnects already holding P's final LSN 6, and the CRC of LSN 6 is `0x2b860769` on both disks. LSN 5 on P is the discarded
record. P accepts silently, and S acknowledges a further deposit. This is the history that revision 1's rule 3 would have
accepted. The earlier failbacks (`later`, `sync`) are the same case in the other direction. Revision 3 refuses both: P has
forked, so P's `Hello` carries an ID that S lacks, and P started as a standby refuses S's `Hello` (rule 4).

## 5b. Codex's R33-B sequence on the current engine (FACT)

Variant `codex6` (`standby_output_codex6.txt`, 3 of 3 runs identical) runs as `later`, with P on `--checkpoint-s 1`.

1. After S catches up across the hole, S stops.
2. P checkpoints. Its WAL retention follows S's acknowledged LSN, so the segment holding the hole is reclaimed. P's disk then
   shows no incomplete group.
3. P restarts, and its recovery finds no hole.
4. The unreseeded S rejoins at LSN 7. The CRC of LSN 6 is `0x2b860769` on both nodes.
5. P accepts S, catches it up, and logs "replication is synchronous again". S acknowledges a new deposit.
6. Promoted, S serves a=1000, b=1005 (P: 1000, 1001).

This is the history rev 2 would have readmitted once its gate released. Under rev 3, S's history ID predates P's fork, so
step 4 is refused.

### Proof obligations

- **PO-1 Agreement.** For any stream bytes and any `[from, to)`: if `read_stream_range` returns true, it delivered exactly
  the records `scan_stream` delivers in that range, in order. If the range contains a discarded LSN, it returns false and
  delivers nothing of that group.
- **PO-2 No reuse.** After recovery, `next_lsn` is above every LSN present in any segment (unchanged).
- **PO-3 Holes are found.** Every recovery of a directory whose retained segments hold an incomplete group reports it in
  `holes`.
- **PO-4 Fork before exposure.** If recovery finds a hole above the recorded fork LSN, a new history ID is durable before the
  node accepts a client op, writes WAL, or answers or opens a replication link.
- **PO-5 History equality.** No record is sent to a standby, and no standby position is counted as acknowledged, unless the
  standby's durable history ID equals the primary's. No checkpoint, reclamation or restart changes this.
- **PO-6 IDs are only obtained by reseed.** A non-empty directory gets a history ID only from a seed whose checkpoint start
  is above the source's fork LSN, or from its own fork. An empty directory may adopt one.
- **PO-7 Migration.** A non-empty directory without `DIR/history` never answers a handshake as a standby.
- **PO-8 Frame atomicity.** No catch-up frame, the last one included, ends inside a group.
- **PO-9 No collateral change.** For directories that never discarded a group and that hold a history ID, recovery output,
  `next_lsn`, `tail_crc` and catch-up frames are identical to today's.

### Regression tests (each fails on `0948576`, passes after)

Codex's five R33-A cases: (1) an incomplete group followed by a later complete record; (2) matching final LSN and CRC despite
an earlier missing group; (3) a reconnecting standby already at the final LSN; (4) rejection or reseed, never silent
acceptance; (5) full-range and partial-range catch-up. And Codex's R33-B sequence.

- **T1 (storage unit, cases 1 and 5).** A group torn at its closing record, then a later segment with a complete record.
  - Assert that `holes` names the group even though the last complete record is the final LSN.
  - Assert `read_stream_range` over `[1, to)`, `[h, to)`, `[h + 1, to)`, `[from < h, h + 1)` and the CRC-check read at
    `h - 1 .. h`. Every range touching the hole returns false and delivers no record of the group, and `[1, h)` returns true.
- **T2 (process, case 4).** Variants `alone`, `later`, `sync` and `heal`. P logs the reseed message, S never installs LSN 5,
  and no promotion serves 1005.
- **T3 (standby side, cases 2 to 4).** The failback direction: P's directory has forked, and its final LSN 6 equals S's. When
  it is started as S's standby, it refuses S's `Hello`.
- **T4 (source side, cases 2 to 4).** Variant `reconnect`. S reconnects at LSN 7 with a matching CRC and is refused for its
  history. LSN 6 is not counted as acknowledged by S.
- **T5 (persistence).** As T4, with P restarted twice after the tear, with and without writes in between. There is exactly
  one fork, and S is still refused.
- **T6 (several holes).** Two torn groups in two retained segments: one fork, recording the lower LSN. A later new hole
  forks again.
- **T7 (property).** Random op streams with transfers and sequenced ops, torn at every 512-byte boundary inside the last
  flush. Check PO-1, PO-2, PO-3 and PO-8, and check that the state built from catch-up output equals recovery's state.
- **T8 (Codex R33-B, six steps).** Variant `codex6`:
  1. A hole is created.
  2. S is refused.
  3. P's checkpoint reclaims the hole, and P restarts.
  4. The unreseeded S reconnects.
  5. S is still refused, and stays refused after a second P restart.
  6. S, reseeded from a checkpoint above the fork, reconnects, catches up and serves P's balances when promoted.
- **T9 (crash window).** Kill P between finding the hole and writing `DIR/history` (a debug hook), then restart it. P forks,
  and no standby was answered in between.
- **T10 (migration).** A non-empty standby directory written by the old binary, with no history file, is refused. A seeded one
  and an empty one are accepted.

### Negative controls

- **N1.** A torn tail that cuts no group: no fork, and catch-up continues with no reseed.
- **N2.** A complete group at the stream's end is delivered and applied.
- **N3 (mutation).** Remove the group buffering from `read_stream_range`: T1 and T7 fail.
- **N4 (mutation; the R33-A counterexample).** Gate on `applied_lsn == last_lsn`: T3 and T4 fail.
- **N5 (mutation).** Compute `holes` from the newest segment only: T6 fails.
- **N6 (mutation).** Keep the history ID in memory only: T5 and T8 fail.
- **N7.** The existing suites pass unchanged (`test_replication`, `test_crash`, `test_sync_readiness`, `test_async_failover`).
- **N8 (mutation; the R33-B counterexample).** Release the refusal when a checkpoint passes the fork LSN (rev 2 rule 5):
  T8 fails at step 5.
- **N9 (mutation).** Write `DIR/history` after the first replication answer: T9 fails.
- **N10 (mutation).** Let a non-empty directory adopt the primary's ID at its handshake: T8 and T10 fail.

## 5c. Implementation on branch `claude/project-thread-kpmmea` (merged as PR #266, `0421bf4`, 2026-12-13)

cody accepted the rev 3 design as a direction on 2026-12-11 (`docs/handoff/AFR_R33_Owner_Decision.md`). The code
follows it, with these differences, each for review:

- **Fork LSN.** `forked_through[s]` records the **highest** dropped LSN of stream s, not the lowest. A recovery forks only
  for a hole above it. With the lowest, a directory holding two holes would fork again at every restart. A stream whose
  next LSN is at or below its recorded fork was removed by a shard-count change and added back; its entry is reset.
- **A history refusal does not mark the standby lost.** `lost_` lasts until the primary restarts, so a reseeded standby
  could not join without one. The refused standby is retried like any refused link. PO-5 still holds: the standby answers
  nothing but the refusal, and only an answered `Hello` counts as an acknowledgement. INF: while a refused standby stays
  refused, the primary retains WAL from its last acknowledgement under the existing retention budget.
- **Seeds above the fork.** Any node that forks, standby or primary, checkpoints before it serves (recovery step 8), so
  every seed it sends starts above the fork. The seed carries only the ID. A node whose ID is not known yet (a standby
  that has not met its primary) answers status 3 (retry); a seed with an all-zero ID is fatal for the fetching standby.
- **Empty standby.** "Empty" means no WAL record, no checkpoint object and every checkpoint start at LSN 1. A standby's own
  empty startup checkpoint does not count. A new space (`init`) never keeps a history file it finds.
- **Wire.** `SNCREPL2` (`Hello.history`, HelloAck status 4) and `SNCSEED2` (`SeedHeader.history`). A peer with another
  magic is answered with a refusal instead of waiting for a longer `Hello`. Since #269: `SNCREPL3`/`SNCSEED3`, which add the lease
  authority (`docs/AFR_LEASE_REUSE.md` 7.9).

**Review (three independent reviewers, told to break it).** Three majors, all fixed with a regression test: a standby
whose checkpoint held no object but started above LSN 1 counted as empty and adopted its primary's ID (T10, reproduced
by the reviewer with processes: the promoted standby lacked all of the primary's accounts); a stream removed and added
back by a shard-count change kept its old fork and did not fork for a new hole (T6b); a standby that forked and was then
promoted could never seed (T11). Minors fixed: a leftover history file in a new space; T10's damage could leave the file
valid (1 in 256); a standby that adopted kept an unknown ID for seeds. Held, per the reviewers: PO-1, PO-8 and PO-9 by
differential fuzzing of old and new readers (4,000 directories); PO-4; the data races and multi-shard adoption; crashes in
`write_history` and `seed_fetch`; old-version peers. Not changed: a standby that drops a group of its own forks and needs a
reseed even when the primary could resend the tail (safe, a cost); PO-3 holds for segments at or after the checkpoint
start, not for older segments kept for a standby (no effect found).

**Tests.** `tests/test_afr_r33.cpp`: T1, T5, T6, T6b, T7, T9, T10. `tests/test_afr_r33.py`: T2 in all four variants
(`later`, `alone`, `sync`, `heal`; each then promotes S, which serves a=1000 b=1000), T4 (after the hole's segment is
reclaimed and two primary restarts), T3 failback, T10, T8 reseed, T11. Each T2 variant fails on main `636aed61` ("S
installed P's WAL across the dropped group (LSN 5): 3 -> 5/6/7") and passes with the fix; the C++ test needs the new
storage API, so on main it is shown through mutations.

**Mutations** (each applied, built, run, reverted): N4 does not apply (no `applied_lsn` gate exists). Run as: cut groups
delivered by `read_stream_range`; `holes` never recorded; the handshake skips the comparison; forks ignored; a standby
with data and no history starts; the seed not writing the history; the history never opened; a zero-object directory
above LSN 1 counted as empty; a regrown stream keeping its fork; no checkpoint after a standby's fork; a new space keeping
a leftover history. Results are in the PR.

**Old versions (T12, run when `SNC_OLD_BUILD` names a build of main).** Against `35350528`: a new primary with an old
standby, and an old primary with a new standby, each refuse the link (the primary degrades, the standby installs nothing),
and a seed fetch across versions fails and leaves no superblock. An old pair in sync, then upgraded: the primary starts a
new history, the standby refuses to start until reseeded, and after a reseed the pair syncs and the promoted standby
serves the primary's balances. Control: with the new build passed as the old one, T12 fails.

**Catch-up endpoints (Codex re-review, T13).** `read_stream_range` filters by LSN, so a range that starts or ends
inside a group delivers part of it (FACT, T13). The sender's endpoints are the standby's next LSN (its recovered tail),
the first LSN of the oldest retained flush, and the end of the previous disk read, which was such a first LSN. All are
group boundaries as long as no flush ends inside a group. The shard appends a group's records within one op and polls
the WAL only between ops (INF, by inspection), so this held, but nothing enforced it. `WalStream::poll` now fails stop
instead of starting a flush while the last record appended (by `append` or a standby's `append_raw`) continues a group.
Negative controls: without the check, or without it for `append_raw`, T13 fails. The fast suites run every transfer and
session group through it without a stop.

**Final verification after B1 (independent reviewer told to break it, 2026-12-13).** No sequence found that leaves part
of a group on a standby or ships WAL across a fork. Fixed: (1) a crash after the fork's history write but before its
checkpoint left the active checkpoint below the hole; the next start did not fork again, so no checkpoint ran and every
seed's catch-up crossed the hole (the standby was refused, never wrong). Recovery now checkpoints whenever a dropped group
lies at or above the active checkpoint's start (T14; fails with the old condition). (2) A data race on the seed's copy of
the history ID; seeding now reads the node's history under its lock, and the copy is gone. Recorded, not changed: a
directory whose role is standby and that has no history file starts as a primary with a new history, so a standby an old
binary already contaminated and then restarted as primary during the upgrade serves what it holds (no binary can detect
that on its disk; the one-time reseed rule covers it); a standby whose frame fails mid-way (a corrupt record or a sender
bug) can be left with an open group and now fails stop at its next flush instead of flushing half the group; an empty
standby that adopted an ID stays refused if its primary later forks (a reseed, like any fork).

**Trial integration (scratch merge of this branch, main `35350528`, #267, #268 and #269; not pushed).** No conflict in
`src/`. #269 makes every replicated node take mint leases from lease blocks, so this branch's tests, and #267's
`test_create_ids`, start replicated nodes that #269 refuses (`test_create_ids` then hangs on its ready pipe instead of
failing). Given lease blocks (`snc::test::lease_blocks` in C++, `--leases` and a lone lease witness in Python), the fast
suite passes 61 of 61. Whichever of #266 and #269 merges second carries that test change.

## 6. Verification requirements

Three-way independent verification, as for every correctness-critical fix: the implementer, an independent reviewer who tries
to falsify PO-1..PO-9, and Codex. Each mutation N3-N6 and N8-N10 must be shown to be caught. Release, ASan+UBSan and TSan suites must pass. Unresolved
cases are reported as unresolved.

## 7. Related gaps (recorded, not part of this fix)

- **Remap recovery** (`engine.cpp:1187` path) never sets `tail_crc`. A standby then answers with CRC 0, and the primary skips
  the tail check (`replication.cpp:418`, `:434`). That is continuity assumed without proof (INF). The history gate does not
  depend on the tail check, but a CRC of 0 should be treated as unproven in the same slice or next to it.
  Rev 3 makes this less urgent: across histories the ID decides, and within one history the CRC check is unchanged.
- The tail check compares one record. Any history that reuses LSNs defeats it (AFR-R-03). The fix above deliberately does not
  depend on it.
- AFR-D-02 is unchanged. Telling an unacknowledged torn tail from lost acknowledged flushes still needs an end-of-log rule.
  This fix only makes the readers agree on what recovery already keeps.
- Rust is not affected (FACT): `rust/src/wal.rs:75` refuses group records, and Rust has no replication.

## 8. Dependencies and the decision for cody

- **B1 pin.** Any production change to `storage.cpp`, `engine.cpp` or the standby start path changes the pinned C++ engine.
  INF: B1 runs SNC Profile A (no standby). The fix touches recovery bookkeeping (PO-5 says it is byte-identical there) and the
  catch-up and handshake paths, which B1 does not exercise. B1 evidence is not reinterpreted.
- **AFR-D-02:** independent (see section 7). **AFR-S-1:** compatible. It applies S-1's "never reuse an LSN, fail closed" rule
  to groups.

**Decisions required from cody:**
1. **Approve the format additions.** These are the `Hello` field, the seed-reply field and the new `DIR/history` file
   (section 5, "What this touches"). They need your explicit yes under the standing rule on wire and on-disk changes.
   Recommended: yes. Without a durable history identity, I found no fail-closed way to stop an unreseeded standby once the
   hole's evidence is reclaimed (section 5b). The alternative is to accept R33-B as an open risk.
2. **When.** Either implement it as its own C++ slice **after B1's runs finish**, with T1-T10, N1-N10 and three-way review,
   or authorize it now as a recorded exception to the B1 pin. Recommended: after B1. The trigger needs a torn write and a
   standby, and B1 runs no standby (INF).
3. **Migration cost.** Accept that every existing standby reseeds once on the fixed binary's first start (rule 7).
   Recommended: yes. It is the only rule that cannot be bypassed after the hole records are gone.
