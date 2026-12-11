# AFR-R-33 disposition: torn atomic group, standby divergence

Status: PROPOSED, revision 2 (section 5 corrected for Codex finding R33-A; the evidence in sections 2-4 is unchanged).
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
| Fixable in the WAL format as built? | **Yes, for histories written after the fix.** The correction (section 5) changes no record, segment or wire byte, and reuses no LSN. Divergence that the pre-fix engine already created cannot be detected without a format change, so it is handled by an operator rule (section 8). |
| Contract decision needed? | **No new contract.** It needs cody's authorization to change C++ while B1 holds the pin (section 8). It is independent of AFR-D-02. |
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

**Revision 2 (2026-12-11), after Codex's review of PR #259, finding R33-A.** Revision 1's rule 3 set the replication tail
when `applied_lsn == last_lsn`. That equality holds in the reproduced history itself: the group starting at LSN 5 is dropped,
and LSN 6 is a later complete record, so both values are 6. Rule 3 therefore advertised continuity across an internal hole.
Section 5a shows that this is reachable today (FACT). Revision 2 drops tail agreement as the test. A node now records
**which** LSNs it discarded, independently of its tail, and refuses continuity whenever a discarded group lies anywhere
in the history a peer would rely on.

One recommendation: **retire and fence.**

1. **One group rule, two readers.** Unchanged from revision 1. Factor out the record-and-group cursor from `scan_stream`
   and use it in `read_stream_range` too. A group's records are released only when its closing record is read. A group cut
   off by a torn tail or a segment end is discarded. When `read_stream_range` meets a discarded LSN, its existing hole rule
   (`storage.cpp:472`, `:480`) returns false. That covers any range touching the hole, full or partial, and the sender
   takes its existing fail-closed path ("needs WAL records no longer on disk: reseed it", `replication.cpp:284-291`).
2. **Record the discarded LSNs.** `StreamScan` gains `holes`: the LSN ranges of every incomplete group it discarded at or
   above `from_lsn`, in every retained segment, not only the newest. `last_lsn` keeps its meaning, so
   `next_lsn = last_lsn + 1` is unchanged and no LSN is reused (AFR-S-1, R-03). Each shard keeps its stream's hole set `H`,
   and keeps it for as long as any hole LSN is at or above its committed checkpoint start.
3. **Continuity gate, source side.** While a shard's `H` is non-empty, `Sender::position_at` refuses every standby on that
   shard, through the existing `diverged()` path: the link is closed, the standby is marked lost and must reseed. The log
   names the hole. The standby's claimed position is never counted as acknowledged (`verify_ack_`,
   `replication.cpp:503-505`). The tail CRC is not consulted. This covers a standby below the hole (its catch-up would cross
   the hole), one at the hole, and one already holding the final LSN with a matching CRC (case 3). It needs no wire change.
4. **Continuity gate, standby side.** A directory whose recovery leaves `H` non-empty refuses to start with `--standby`. It
   exits with a named error ("discarded atomic group at LSN n: reseed this standby"). `H` only appears at recovery, so a
   check at startup is enough. The same rule covers a standby that tears its own flush while applying a frame. Today such a
   standby would advertise the dropped record's CRC, and the primary would resume after it.
5. **Gate release.** `H` empties only when a committed checkpoint's start passes every hole LSN. From then on, no retained
   segment, disk range or memory chunk can reach a hole. Liveness: until then every standby of the shard must reseed, and a
   seed of a checkpoint older than the hole would loop. So after a recovery that discards a group, the primary should take a
   checkpoint before serving seeds (the periodic checkpoint does this within `--checkpoint-s`).
6. **No other consumer changes.** The consumers are recovery (`engine.cpp:1124`, `:1187`), disk catch-up (`replication.cpp:163`)
   and `tests/test_replication.cpp:229`. Live shipping and seeding read no ranges below a restart. For every stream with an
   empty `H`, recovery, `next_lsn`, `tail_crc` and catch-up are byte-identical to today.

**Does `H` need a durable marker?** Not for histories written by a fixed binary (FACT and INF, argued from code):
- The torn bytes stay on disk. Every recovery rediscovers the same discarded group (FACT: the repro's P drops LSN 5 again on
  each restart).
- A group never spans segments: rollover happens before a whole flush (`storage.cpp:655-660`).
- Startup only unlinks a segment named `next_lsn`, which lies above every retained LSN (`storage.cpp:522-526`).
- The segment holding a hole is removed only by checkpoint reclaim, and only once a committed start has passed it, which is
  exactly when rule 5 releases the gate.

So `H` is a deterministic function of the retained segments and the committed start, and a restart cannot lose it. Note
that a rewind (section 4) would have unlinked the torn segment named `next_lsn` and destroyed this evidence.

**What no format-preserving rule can see.** Divergence that the pre-fix engine already created is invisible. A standby that
caught up across a hole holds `[5 (flag), 6]`, and its own recovery reads that as one complete group (FACT: S restarted serves
b = 1005). Nothing in the format says that LSN 6 was not the group's closing record. A primary that checkpointed past its hole
no longer has `H` either. Detecting that would need a format change, such as linking group records or adding a history
fingerprint to the handshake. That belongs to D-06/D-02, and I am not proposing one here. **Operator rule instead:** on the
first start of the fixed binary, reseed every standby whose directory was ever caught up from disk. That is all of them,
unless proven otherwise. This is a decision for cody (section 8).

Cost: every standby of a shard whose recovery discarded a group is reseeded until a checkpoint passes the hole. A standby that
received the torn flush live is already reseeded today (`replication.cpp:413`, or the tail check). A sync primary runs degraded,
under its witness grant, until the reseed completes.

## 5a. Case 3 on the current engine (FACT)

Variant `reconnect` (`standby_output_case3.txt`, 3 of 3 runs identical) runs as `later`, then restarts S once more. S
reconnects already holding P's final LSN 6, and the CRC of LSN 6 is `0x2b860769` on both disks. LSN 5 on P is the discarded
record. P accepts silently, and S acknowledges a further deposit. This is the history that revision 1's rule 3 would have
accepted. The earlier failbacks (`later`, `sync`) are the same case in the other direction. Revision 2 refuses both: P has
`H = {5}`, so P refuses S at the handshake (rule 3), and P started as a standby refuses to start (rule 4).

### Proof obligations

- **PO-1 Agreement.** For any stream bytes and any `[from, to)`: if `read_stream_range` returns true, it delivered exactly
  the records `scan_stream` delivers in that range, in order. If the range contains a discarded LSN, it returns false and
  delivers nothing of that group.
- **PO-2 No reuse.** After recovery, `next_lsn` is above every LSN present in any segment (unchanged).
- **PO-3 Holes are stable.** `H` is a function of the retained segments and the committed checkpoint start. Every recovery
  of the same directory computes the same `H`, and no step deletes a hole's bytes while the hole is at or above that start.
- **PO-4 Source gate.** While `H` is non-empty, no record is sent to any standby on that shard, and no standby position is
  counted as acknowledged, whatever its claimed LSN and tail CRC.
- **PO-5 Standby gate.** A directory with non-empty `H` never answers a replication handshake.
- **PO-6 Release.** `H` empties only when a committed checkpoint's start exceeds every hole LSN. After that, no retained
  segment, catch-up range or memory chunk contains a hole LSN.
- **PO-7 Frame atomicity.** No catch-up frame, the last one included, ends inside a group.
- **PO-8 No collateral change.** For streams with empty `H`, recovery output, `next_lsn`, `tail_crc` and catch-up frames are
  identical to today's.

### Regression tests (each fails on `0948576`, passes after)

Codex's five cases: (1) an incomplete group followed by a later complete record; (2) matching final LSN and CRC despite an
earlier missing group; (3) a reconnecting standby already at the final LSN; (4) rejection or reseed, never silent
acceptance; (5) full-range and partial-range catch-up.

- **T1 (storage unit, cases 1 and 5).** A group torn at its closing record, then a later segment with a complete record.
  - Assert that `holes` names the group even though the last complete record is the final LSN.
  - Assert `read_stream_range` over `[1, to)`, `[h, to)`, `[h + 1, to)`, `[from < h, h + 1)` and the CRC-check read at
    `h - 1 .. h`. Every range touching the hole returns false and delivers no record of the group, and `[1, h)` returns true.
- **T2 (process, case 4).** `standby_divergence.py`, variants `alone`, `later`, `sync` and `heal`. P logs the named reseed
  message, S never installs LSN 5, and no promotion serves 1005.
- **T3 (standby gate, cases 2 to 4).** The failback direction: P's directory, with `H = {5}` and final LSN 6 equal on both
  nodes, started with `--standby`, refuses with the named error.
- **T4 (source gate, cases 2 to 4).** Variant `reconnect`. S reconnects at LSN 7 with a CRC that matches. P refuses it as
  diverged and does not count LSN 6 as acknowledged by S.
- **T5 (persistence).** As T4, but P is restarted twice after the tear, with and without writes in between, before S
  reconnects. The gate still holds. After a committed checkpoint past the hole and a reseed of S, replication resumes normally.
- **T6 (several holes).** Two torn groups in two retained segments. `H` holds both, and the gate holds until the start passes
  the later one.
- **T7 (property).** Random op streams with transfers and sequenced ops, torn at every 512-byte boundary inside the last
  flush. Check PO-1, PO-2, PO-3 and PO-7, and check that the state built from catch-up output equals recovery's state.

### Negative controls

- **N1.** A torn tail that cuts no group: `H` stays empty and catch-up continues with no reseed.
- **N2.** A complete group at the stream's end is delivered and applied.
- **N3 (mutation).** Remove the group buffering from `read_stream_range`: T1 and T7 fail.
- **N4 (mutation; the R33-A counterexample).** Gate on `applied_lsn == last_lsn` instead of `H`: T3 and T4 fail.
- **N5 (mutation).** Compute `holes` from the newest segment only: T6 fails.
- **N6 (mutation).** Keep `H` in memory only, without recomputing it at recovery: T5 fails.
- **N7.** The existing suites pass unchanged (`test_replication`, `test_crash`, `test_sync_readiness`, `test_async_failover`).

## 6. Verification requirements

Three-way independent verification, as for every correctness-critical fix: the implementer, an independent reviewer who tries
to falsify PO-1..PO-8, and Codex. Each mutation N3-N6 must be shown to be caught. Release, ASan+UBSan and TSan suites must pass. Unresolved
cases are reported as unresolved.

## 7. Related gaps (recorded, not part of this fix)

- **Remap recovery** (`engine.cpp:1187` path) never sets `tail_crc`. A standby then answers with CRC 0, and the primary skips
  the tail check (`replication.cpp:418`, `:434`). That is continuity assumed without proof (INF). The `H` gate does not
  depend on the tail check, but a CRC of 0 should be treated as unproven in the same slice or next to it.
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
1. **When.** Either implement section 5 as its own C++ slice **after B1's runs finish**, with T1-T7, N1-N7 and three-way
   review, or authorize it now as a recorded exception to the B1 pin. Recommended: after B1. The trigger needs both a torn
   write and a standby, and B1 runs no standby (INF).
2. **Legacy histories.** Either accept the operator rule (reseed every standby once on the first start of the fixed binary),
   or ask for a format-level history check under D-06/D-02. Recommended: the operator rule. No production deployment needs a
   migration today, and the format question already belongs to D-06/D-02.
