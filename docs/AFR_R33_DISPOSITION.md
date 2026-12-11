# AFR-R-33 disposition: torn atomic group, standby divergence

Status: PROPOSED (evidence and a correction design). Nothing here changes C++ code, the WAL format,
the replication protocol or any contract. The C++ engine stays pinned for Track B B1.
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
| Fixable in the WAL format as built? | **Yes.** The recommended correction (section 5) changes no record, segment or wire byte, and reuses no LSN. |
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

One recommendation: **retire and fence.**

1. **One group rule, two readers.** Factor out the record-and-group cursor from `scan_stream` and use it in
   `read_stream_range` too. A group's records are released only when its closing record is read. A group cut off by a torn
   tail or a segment end is discarded and not counted as delivered. `read_stream_range` then hits a dropped group as an LSN
   it cannot deliver. Its existing hole rule (`storage.cpp:472`, `:480`) returns false, and the sender takes its existing
   fail-closed path ("needs WAL records no longer on disk: reseed it", `replication.cpp:284-291`).
2. **Keep numbering and applied history apart.** `StreamScan` gains `applied_lsn`/`applied_crc`: the last record of the last
   complete group. `last_lsn` keeps its meaning (the highest LSN on disk), so `next_lsn = last_lsn + 1` is unchanged and no
   LSN is ever reused (AFR-S-1, R-03).
3. **Honest position.** Recovery sets the replication tail (`engine.cpp:1129`, `set_wal_tail`) only when
   `applied_lsn == last_lsn`. A node whose recovered tail is a dropped group must not answer a standby handshake. It refuses
   locally with a named operator error ("WAL tail ends in a dropped atomic group at LSN n: reseed this standby"), with no
   wire change. Primaries are unaffected: they keep serving and write past the hole.
4. **No other consumer changes.** The consumers are recovery (`engine.cpp:1124`, `:1187`), disk catch-up (`replication.cpp:163`)
   and `tests/test_replication.cpp:229`. Live shipping, seeding and checkpoints neither read these ranges nor depend on
   `last_crc`. Recovery behaviour is byte-identical for every stream without a dropped group.

Cost: a standby that was behind the primary when a group tore must be reseeded. It cannot catch up across the hole. A standby
that received the flush live is already reseeded today, by the length/CRC divergence check (`replication.cpp:413`).

### Proof obligations

- **PO-1 Agreement.** For any stream bytes and any `[from, to)`: if `read_stream_range` returns true, it delivered exactly
  the records `scan_stream` delivers in that range, in order. If the range contains a record `scan_stream` drops, it returns
  false and delivers nothing of that group.
- **PO-2 No reuse.** After recovery, `next_lsn` is above every LSN present in any segment (unchanged by the fix).
- **PO-3 Honest tail.** A node reports `next_lsn = N` with a tail CRC only if record N−1 belongs to a complete group that its
  recovery or apply path installed.
- **PO-4 Frame atomicity.** No catch-up frame, the last one included, ends inside a group.
- **PO-5 No collateral change.** For streams without a dropped group, recovery output, `next_lsn`, `tail_crc` and catch-up
  frames are identical to today's.

### Regression tests (each fails on `0948576`, passes after)

- **T1 (storage unit).** The repro as a test: a group torn at its closing record, then a later segment. Assert that
  `read_stream_range` over the group returns false and delivers no record of it, that it still returns true over
  `[1, group_start)`, and that `applied_lsn = group_start - 1`.
- **T2 (process).** `standby_divergence.py`, all four variants. P logs the reseed message, S never installs LSN 5, and when S
  is forced to promote it serves P's recovered balances (or is refused as unseeded). Neither failback is accepted silently.
- **T3 (honest tail).** A directory whose WAL ends in a dropped group, started with `--standby`, refuses with the named error.
- **T4 (property).** Random op streams with transfers and sequenced ops. Tear at every 512-byte boundary inside the last
  flush. Each time, check PO-1, PO-2 and PO-4, and check that the state built from catch-up output equals recovery's state.

### Negative controls (must not change)

- **N1.** A torn tail that cuts no group: catch-up continues across it with no reseed.
- **N2.** A complete group at the stream's end is delivered and applied.
- **N3.** A mutation that removes the group buffering from `read_stream_range` makes T1, T2 and T4 fail.
- **N4.** A mutation that sets the tail from `last_lsn` makes T3 fail.
- **N5.** The existing suites pass unchanged (`test_replication`, `test_crash`, `test_sync_readiness`, `test_async_failover`).

## 6. Verification requirements

Three-way independent verification, as for every correctness-critical fix: the implementer, an independent reviewer who tries
to falsify PO-1..PO-5, and Codex. T4 must be shown to catch N3. Release, ASan+UBSan and TSan suites must pass. Unresolved
cases are reported as unresolved.

## 7. Related gaps (recorded, not part of this fix)

- **Remap recovery** (`engine.cpp:1187` path) never sets `tail_crc`. A standby then answers with CRC 0, and the primary skips
  the tail check (`replication.cpp:418`, `:434`). That is continuity assumed without proof (INF). It is the same class as
  PO-3 and should be considered with it.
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

**Decision required from cody (one):** authorize implementing section 5 as its own C++ slice **after B1's runs finish**,
with T1-T4, N1-N5 and three-way review, or else authorize it now as a recorded exception to the B1 pin. Recommended: after
B1. The trigger needs both a torn write and a standby that is behind its primary, and B1 runs no standby (INF).
