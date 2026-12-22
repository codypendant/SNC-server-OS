# AFR-D-02: end-of-log rule that never loses an acknowledged write silently (design, PROPOSED)

Status: **PROPOSED, docs only.** It goes to Codex and Duet for review, then to cody for the decisions in section 9.
It accepts, freezes and builds nothing. It authorizes no engine code, no wire or format change and no R640 run.

Authority: when cody asked "What's next?" (2026-12-22 06:27 UTC), the coordinator chose this step under its standing
autonomy for docs and analysis. Codex answered the same question; cody relayed the reply as a screenshot. Codex agreed
that AFR-D-02 is the next priority and set five requirements. Section 10 maps the design to them.

Labels:
- **FACT-SNC**: read in this repository at `238f2975`, cited by file and line.
- **FACT-RUN**: observed in a run recorded under `experiments/afr_d02_silent_loss/`.
- **EXT**: read in another project's primary source; the URL and commit are given.
- **INF**: argued here, not tested.
- **HYP**: a guess that needs a measurement or a test.

## 1. Result

- **D-02 is open in both engines.** On today's main, damage inside the newest WAL segment starts recovery with no
  error. So does a zeroed flush there. Every acknowledged write from the damage onward is dropped. The C++ engine then
  writes new records under the lost LSNs. FACT-RUN, 3 runs of 3, C++ and Rust (section 3).
- **One more silent-loss path, not recorded before.** Proposed as **AFR-R-50**, FACT-RUN on a hand-built disk state,
  section 3, case 6: if a crash loses a spare segment's unsynced rename and its first write is lost,
  `adopt_spare` unlinks the file. That deletes every later acknowledged flush in it before the scan starts.
- **The November design is still on HOLD.** That design is candidate (c): K1 frames, a separate K2 watermark file, the
  four-slot record and R-CHAIN. It waits on an unmeasured cost (E-2) and on the owner's ambition question, Y7. This
  document proposes a smaller design, which replaces K2 and defers R-CHAIN:
  1. **Flush frames.** A 72-byte frame record opens every flush and a second one closes it. Each frame is bound to
     its segment by a random nonce. Neither adds a write or a sync. Only one flush is in flight per stream. So a valid
     frame found after the end of the log proves that everything before its flush's first LSN was durable, and the
     missing records are damage, not a torn tail.
  2. **What stays open locally:** damage that starts inside the newest acknowledged flush, or that runs from earlier
     records to the end of the log. On one copy, nothing written before the acknowledgement can tell that damage from
     a crash during the flush (section 6). Two remedies:
     - a replicated group covers it, with a rule that a restarting primary never discards a standby that holds more;
     - a single copy needs a mirror write or a seal, or it states the residual.

     Which of the three it gets is decided on an R640 measurement against the frozen 10% limits.
  3. **Metadata rollback (AFR-R-23):** build the four-slot node record in the same format bump.
     `docs/AFR_001_D02_CRASH_DESIGN.md` section 2 already designed it and `MetaWatermark.tla` checked it.
- Section 9 gives one recommendation for each decision.

## 2. What is open today (verified at `238f2975`)

| Item | State on main | Source |
|---|---|---|
| AFR-D-02 end-of-log rule | **HOLD** since 2026-11-16; nothing selected | FACT-SNC `docs/SNC_GUARANTEES.md` 390; `docs/handoff/PR148_Owner_Decisions.md` section 4 |
| AFR-R-01 silent loss on newest-segment damage | **DEFECT, unfixed**; AFR-S-1 was never built | FACT-SNC register row R-01; `src/core/storage.cpp:636-656` |
| AFR-R-03 LSN reuse after a truncation | **unfixed** for the case above: the new segment is named at the lost LSN | FACT-SNC `storage.cpp:815-819`; FACT-RUN case 1 |
| AFR-G-14 no silent loss | (a) VIOLATED, (b) ABSENT | FACT-SNC register row G-14 |
| AFR-R-23 superblock falls back to the older copy | **UNRESOLVED** | FACT-SNC `storage.cpp:473-483`; FACT-RUN case 5 |
| AFR-R-32 unknown superblock format read as damage | **DEFECT** | FACT-SNC `storage.cpp:459-462` |
| AFR-R-50 (proposed) spare adoption unlinks a spare whose header is unreadable | **new**, see section 3 | FACT-SNC `storage.cpp:1004-1005`, `:1098-1112`; FACT-RUN case 6 |
| O-FLOOR (checkpoint, floor and reclaim under faults) | open; model M-1 was never authorized | FACT-SNC `docs/AFR_001_DURABILITY_CONTRACT.md` section 9 |
| Provisional cost limits | at most 10% throughput reduction and at most 10% p99 acknowledgement-latency increase. A mechanism that permits silent loss under a covered fault is disqualified, whatever its performance | FACT-SNC `docs/handoff/PR149_150_Owner_Direction.md` lines 30-40 |

What changed since the November design (FACT-SNC), and what each change buys:
- **AFR-R-49 is fixed** (#431). Every writer `flock`s its WAL files, and recovery passes a barrier over all of them.
  So a dead process's in-flight write cannot land after recovery has read the file. This is the November V8-L, now
  built. The frame rule depends on it (section 7, B3).
- **AFR-R-33 is fixed** (#266). When recovery drops an atomic group, `DIR/history` forks a random history ID. The
  writer also refuses to flush inside an open group (`storage.cpp:940-944`).
- **AFR-R-38, R-46, R-47 and R-48 are fixed:** listing errors and segment-name errors fail closed.
- **Damage in an older segment already refuses** (FACT-RUN case 4). Once the walk stops early, the next segment's
  first LSN no longer meets the stream's end (`storage.cpp:704-706`). The open gap is therefore **the newest segment
  only**, plus the spare path of case 6.
- **The Rust core refuses a valid record found more than `MAX_FLUSH` (2 MiB) past the end** (`rust/src/wal.rs:209-215`).
  Small flushes all fall inside that window, so this check does not catch cases 1-3 (FACT-RUN).

## 3. Reproduction (FACT-RUN)

`experiments/afr_d02_silent_loss/` holds the README, `repro.cpp`, `rust_repro.rs` and the outputs. Each case runs the
same steps:
1. create one account with a balance of 1000;
2. restart;
3. make eight acknowledged deposits of 1, each its own flush on its own 4 KiB block;
4. stop cleanly;
5. damage the data;
6. restart.

Each engine ran three times, with identical output every time.

| Case | Damage | C++ | Rust |
|---|---|---|---|
| 1 | 4 bytes in deposit 3's record; flushes 4-8 intact | starts; balance **1002 of 1008**; LSN 4 written again with other content | starts; balance 1002 |
| 2 | deposit 3's whole block zeroed (a lost write); flushes 4-8 intact | starts; balance 1002; LSN 4 reused | starts; balance 1002 |
| 3 | the last acknowledged flush zeroed | starts; balance 1007; LSN 9 reused | starts; balance 1007 |
| 4 | as case 1, in a segment that is no longer the newest | **refuses** | not run |
| 5 | newest superblock copy damaged | starts on the older copy: generation goes from 3 to 2, and the lease block falls back to the previous block | not run |
| 6 | the newest segment renamed to `spare.tmp`, with its header block and first flush zeroed: a lost rename plus a lost first write | starts; balance **1000 of 1008**: all eight deposits are gone | not run |

**Why (FACT-SNC):**
- `SegmentWalk::next_group` ends a segment at the first invalid record or zero block, and reports it as a torn tail
  (`storage.cpp:636-656`).
- `scan_stream` only counts that torn tail (`:730`).
- The writer then unlinks the segment named at the next LSN and creates a new one there (`:815-819`).
- Case 6: `take_spare` renames the spare without syncing the directory, on purpose (`:1004-1005`). `adopt_spare`
  unlinks any `spare.tmp` whose header does not check (`:1110`).

Case 6's disk state was built by hand. Reaching it needs a rollover onto a spare and then a crash before a later
directory sync, which is INF and was not run.

**Not run, inferred from code (INF).** A primary can restart with a shortened log and find its standby longer. It then
calls the standby "lost", logs "a primary crash lost them after shipping" and asks for a reseed
(`src/core/replication.cpp:443-449`, `:459-461`). If a media fault shortened the log, the standby holds acknowledged
writes, and a reseed from the primary erases them. That is case 3 in a replicated group. Section 8 lists an
end-to-end run.

## 4. Prior art (primary sources)

- **EXT, Pebble** (CockroachDB's storage engine), `record/record.go` and `record/log_writer.go`,
  `cockroachdb/pebble@cc74a0dc`.
  - The "WAL sync" chunk format adds an 8-byte `SyncOffset` to every chunk header. The source says: "SyncOffset is a
    promise that the log should have been synced up until the offset" (`record.go:91`).
  - The writer sets it after every successful sync (`log_writer.go:750-753`) and writes it into later chunks
    (`:1139`).
  - On an invalid or zeroed chunk, `readAheadForCorruption` (`record.go:466`) reads on. A later valid chunk whose
    promise covers the bad offset means corruption. Reaching end of file without one means a torn tail.
  - The comment says this detects corruption only "in some circumstances" (`:88`).
  - INF: it cannot see a lost newest chunk, the same hole as section 6.
- **EXT, etcd** `server/storage/wal/decoder.go` and `wal.go`, `etcd-io/etcd@a859bf2e`.
  - `isTornEntry` (`decoder.go:168`) accepts a bad record as torn only in the last file, and only when some
    sector-sized chunk of it is all zeros. Any other CRC failure is an error (`:146-149`).
  - After reading, etcd zeroes the tail beyond the last valid offset (`wal.go:560-573`).
  - INF: etcd relies on Raft peers for a lost newest entry; locally it cannot see one either.
- **EXT, TigerBeetle** `src/vsr/superblock_quorums.zig`, `tigerbeetle/tigerbeetle@aea893f0`.
  - The superblock keeps 4 copies. It opens with a quorum of 2 and verifies with 3
    (`superblock_quorums.zig:59-74`).
  - It refuses to open on `QuorumLost`, `Fork` or `ParentSkipped` (`:138-175`) instead of falling back silently.
  - The journal's rules come from Duet's verified reading (`investigations/duet/outside-research`, area B, lead 2),
    not re-read here: a bad prepare counts as torn only when the highest op is certain; more torn slots than writes in
    flight means corruption; with one replica, a faulty message aborts.
- **FACT-SNC, summarised in `docs/AFR_001_DURABILITY_CONTRACT.md` section 8:** Protocol-Aware Recovery (Alagappan et
  al., FAST 2018). Telling a crash from corruption at the end of a log needs redundancy: a watermark or a peer.

**What we take (INF):**
- From Pebble: carry the durable point inside the log, in a form that fits SNC's one-flush-in-flight rule (C2), so
  that one LSN in a frame is enough.
- From etcd and TigerBeetle: a tail counts as torn only when that can be proved.
- From TigerBeetle: refuse instead of falling back for metadata.

Nothing is adopted or copied.

## 5. Design (PROPOSED)

### 5.1 Flush frames (both engines)

- **The segment header carries a random 64-bit nonce** in the field that is 0 for WAL today (offset 16). The writer
  draws it with `getrandom` when it formats the segment.
- **Every flush starts with a frame and ends with a frame.** A frame is a normal 56-byte record header with
  `type = 6` (FRAME) and `lsn` set to the flush's first LSN. Its object id, version and type id are zero. It carries a
  16-byte payload: the flush's last LSN and the segment nonce.
  - The opening frame starts on the flush's first block boundary.
  - The closing frame is the last record before the padding.
  - Each frame is 72 bytes, with the CRC computed as for any other record.
- **A frame takes no LSN.** Replay never sees one.
- **Replication never ships a frame.**
  - The sender gets the records only (`on_flush`, `storage.cpp:951`).
  - Disk catch-up (`read_stream_range`) skips frames.
  - A standby writes its own frames for its own flushes.

  A flag bit on the first record would not work. The standby appends the primary's records byte for byte, CRC
  included, and its flushes start at other records.
- **Buffer layout.** Today the space in front of the active buffer carries the segment header (`storage.cpp:972-978`),
  and `O_DIRECT` needs aligned writes. The frames need their own reserved space. This is an implementation detail for
  the build, with tests.
- **Format version 2** applies to WAL segments, checkpoint parts and the superblock: they share `kFormatVersion`
  (`storage.cpp:90-107`).
  - A v1 binary refuses a v2 segment header (`header_ok`, `:93`).
  - Superblock slots in v2 read as absent to a v1 binary, so it refuses the directory with "data present"
    (`engine.cpp:1081-1087`).
  - As with LB-2, v1 directories are not carried forward: they are test and lab data.
  - The replication Hello and seed magics are bumped, so a mixed-version pair refuses to connect.

### 5.2 The end-of-log rule (recovery, per stream)

Let `e` be the first LSN the walk does not find, which is today's end of the log.

1. **Refuse** if the rest of the newest segment, read only at 8-byte record positions inside blocks, holds a frame
   that meets all of these conditions:
   - its CRC is valid;
   - it carries this segment's nonce;
   - its last LSN is at least its first LSN;
   - its first LSN is greater than `e`.

   The error names the LSN: "acknowledged WAL records missing from LSN e".

   Why (INF): a flush is submitted only after the previous one has completed. `poll` is the only caller of
   `start_flush` (`storage.cpp:939-946`), and `inflight_` is cleared only in `flush_done` (`:1121`), after the write
   and its `RWF_DSYNC` complete. So a frame with first LSN `f > e` proves that every LSN below `f` was durable and may
   have been acknowledged, `e` included.
2. **Discard as a torn tail, as today,** when a frame after the end has a first LSN `<= e`. That is the flush that was
   in flight at the crash.
3. **Treat a valid data record after the end, with no frame proving the gap, as a torn tail.** It can belong to the
   in-flight flush. The Rust `MAX_FLUSH` window stays as an extra check, and its accounting must include frame
   bytes.
4. **Damage in an older segment** already refuses (section 2). Unchanged.
5. **Spare adoption (AFR-R-50).** A `spare.tmp` with an invalid header but non-zero content after block 0 refuses
   instead of being unlinked. Syncing the directory after the rename would also close the window; it costs one
   directory sync per segment and is measured with the rest.
6. **With `wal_sync = none`** (development only, `storage.h:187`), flushes are not ordered on the device, so the rule
   could refuse after a crash alone. That mode stays outside every guarantee and skips step 1.

After a refusal, nothing starts and no LSN is reused. The LSNs reused after an accepted torn tail were never
acknowledged, which G-15 allows. The cases section 5.3 leaves open on one copy are the exception: there the reused
LSNs were acknowledged.

### 5.3 What one copy cannot see, and how it is covered

The rule cannot fire when no valid frame of a later flush survives. One fault leaves two cases undetected [INF]:
- **U-a:** the damage starts inside the newest acknowledged flush. Every frame after it has first LSN `<= e`.
- **U-b:** the damage runs from an earlier flush to the end of the log. This covers a lost newest flush, and one
  misdirected write over the last flushes.

The closing frame narrows U-b. A fault that spans the end of flush `N` and the first block of the newest flush is
caught by that flush's closing frame, unless the fault reaches the closing frame too. Section 6 shows that U-a and U-b
cannot be detected on one device without a second copy of the flush or a durable write after it.

- **Replicated group** (`m = 2`, the default), while the group is not degraded: **rule PY**, "the primary yields".
  - A restarting primary compares its end with the in-sync standby's **before its first append**. Today
    `finish_recovery` creates the WAL, starts the sender and may append in `apply_reseal()` before any handshake
    (`shard.cpp:2002-2011`).
  - A standby that is ahead, or whose tail CRC differs at the primary's end, is never reseeded from the primary. The
    primary stops serving that group as primary and asks the witnesses to promote the standby. It then rejoins as a
    standby by reseed (`--rejoin`, already built).
  - Unacknowledged records the standby holds are kept, which is safe.

  This is INF. It changes the HA path and touches the conditionally frozen R2′, so it needs its own design slice and
  cody's yes before any code. **In degraded mode the group is a single copy:** past the standby timeout, the primary
  acknowledges on local durability alone (`shard.cpp:2423-2437`, reported under G-12). In those windows U-a and U-b
  are the single-copy case below.
- **Single copy** (a standalone node, a group with `m = 1`, or a degraded window). One of three:
  - **(i) Mirror.** Every flush is written to two places at once, in two preallocated files, and the acknowledgement
    waits for both. Recovery takes the longer valid prefix of the two. Keeping unacknowledged records is safe, as
    under PY. Cost: about twice the WAL write bandwidth and IOPS; latency is about the slower of two parallel writes
    [HYP].
  - **(ii) Seal.** An acknowledgement waits until a later frame vouching for it is durable. When no later flush is
    pending, the writer issues a frame-only flush at once. Cost: about one extra sync of latency [HYP].
  - **(iii) Residual.** State that "LOCAL_DURABLE on a single copy does not survive damage that starts inside, or
    reaches through, the newest acknowledged flush."

  The R640 measurement in section 8 decides. If the mirror or the seal is adopted, it is adopted with no flag.

### 5.4 Metadata rollback (AFR-R-23, AFR-R-32)

- **Build the four-slot node record** of `docs/AFR_001_D02_CRASH_DESIGN.md` section 2 for the superblock:
  - two mirrored pairs in two files, with the slots spaced apart;
  - the node acts on a generation only after both copies are synced;
  - before acting, recovery rewrites both copies of the chosen generation;
  - two valid slots with the same generation and different bytes refuse.

  `MetaWatermark.tla` revisions 1-4 checked this within small bounds (FACT-SNC `docs/AFR_001_D02_MODEL.md`).
- **No quorum of four, unlike TigerBeetle** (INF). SNC's budget is one media fault, and two pairs cover it. A quorum of
  four buys nothing more under that budget.
- **An unknown `format` in any slot refuses** (R-32) instead of being skipped.
- **A whole-file restore** (FM-8 at file level) stays outside the fault model, as the contract already says.

### 5.5 What this replaces in the November package (proposed)

| November item | Here |
|---|---|
| K1 frames (magic, nonce, term, LSN range, CRC per flush) | **kept, in smaller form:** first and last LSN plus the segment nonce, at both ends of each flush. The term is dropped, because today's code has no in-place truncation (see 7, B11) |
| K2 per-stream watermark file, serial watermark writer, the step 2.7 lowering | **dropped.** The frames carry the durable point inside the log; U-a and U-b go to 5.3 |
| Four-slot node record (U3) | **kept**, built for the superblock |
| R-CHAIN, OD-2 binding `(L + 1, nonce)` | **deferred** until an in-place reconciliation truncation (R6.3) is built |
| V8-L locks | **built** (#431) |

## 6. Why the newest flush needs a second copy or a later write (INF)

- The acknowledgement of flush `N` is sent when its write and sync complete.
- A lost write (the device reports success but never stores the data) leaves the same bytes as a crash before the
  write. Damage inside `N` leaves the same bytes as a torn `N`.
- No record written before `N` completes can show that `N` completed.

So one of three things has to witness it:
- a copy of `N` written alongside it, on this device or on another: the mirror, or sync replication;
- a durable write after `N` completes, which the acknowledgement waits for: the seal, or K2;
- nothing, which leaves the residual.

Pebble and etcd stop at the third (section 4).

## 7. Trying to break it

An independent Opus reviewer was asked to break draft 1, working from the code alone. Its findings are folded in
above: frame forgery, faults spanning two flushes, AFR-R-50, PY ordering, degraded mode, the mirror option and the
format scope. The reviewer could not find a crash-only false refusal under the default configuration.

| # | Case | Result |
|---|---|---|
| B1 | crash during flush `N`; `N`'s opening frame landed and some records tore | frames carry first LSN `<= e`: torn tail, no refusal |
| B2 | crash during `N`; its opening frame tore, its closing frame landed | closing frame's first LSN `<= e`: torn tail |
| B3 | a dead process's late write lands after recovery | would refuse after a crash alone, because a frame shows `f > e`. The AFR-R-49 barrier (#431) prevents it. If that barrier ever fails, the result is a false refusal, never silent loss |
| B4 | lost write of a middle flush (case 2) | the next flush's frames show `f > e`: refuse |
| B5 | CRC damage in a middle record (case 1) | same: refuse |
| B6 | lost or zeroed newest flush (case 3) | **U-b**, 5.3 |
| B7 | damage inside the newest acknowledged flush | **U-a**, 5.3 |
| B8 | one fault zeroing the end of `N` and the first block of the newest flush | the newest flush's closing frame shows `f > e`: refuse |
| B9 | a client payload containing bytes shaped like a frame, left in a torn tail | refused only if it carries this segment's random nonce, and the nonce never leaves the node. Frames are read only at record positions, so no false refusal is expected [INF] |
| B10 | a misdirected write copying a frame from another segment or stream into the tail | the nonce differs, so it is ignored |
| B11 | a future in-place truncation to `L` (R6.3) leaves frames above `L` | they would refuse after a legitimate truncation, so any such truncation must first void them (the November binding). Not reachable today: a diverged standby is reseeded into a fresh directory (FACT-SNC `docs/REPLICATION.md` 228-245) |
| B12 | a v1 binary on a v2 directory | refuses (5.1) |
| B13 | a newest segment created from a spare, rename lost, first write lost (case 6) | refuses under 5.2 step 5 |
| B14 | `wal_sync = none` | outside every guarantee; step 1 skipped |
| B15 | the device lies about FLUSH/FUA (FM-9) | out of scope, as before. Power-loss protection on the R640's SSD is still unverified |
| B16 | rule PY when the standby is ahead only by records the primary never acknowledged | a failover that today's code avoids. This is an availability cost, not a safety one; its size is UNRESOLVED. Today the primary also has no durable memory of whether its standby was in sync |
| B17 | seeding | it sends the checkpoint only, not WAL segments (`seed.cpp:185-187`), so no frames move |

## 8. Measurements and experiments (planned, none authorized)

- **R640 cost card.** It is written after Codex and Duet approve this design, and runs only on cody's go.
  - Configurations: one shard and sixteen; sync pair and single copy.
  - Workload: as in `docs/X2_PREREG.md`.
  - Four arms: v1 baseline, frames, frames with the mirror, frames with the seal.
  - Thresholds, fixed before any results: the frozen 10% throughput and 10% p99 limits, under X-2's
    confidence-interval and control rules. An inconclusive result is UNRESOLVED.
  - HYP: frames cost near zero; the mirror costs bandwidth, not latency; the seal costs about one sync of p99.
  - The card needs harness code, so it follows a build go.
- **Correctness tests in the build:**
  - cases 1-6 as regression tests in both engines;
  - mutations of the rule: drop step 1; use `>=` instead of `>`; ignore the nonce; drop the closing frame;
  - B1-B3 and B8 as crash tests;
  - dm-log-writes replay on the hosted durability job.
- **Evidence for rule PY.** An end-to-end run of the replicated case 3: kill the primary, zero its last flush, restart
  it before failover. This turns section 3's INF into FACT before PY is designed.

## 9. Decisions for cody (one recommendation each)

| # | Decision | Recommendation |
|---|---|---|
| D02-1 | Adopt flush frames and the end-of-log rule (5.1, 5.2) in both engines, with format 2 for the WAL, checkpoint parts and superblock. v1 directories are not carried forward. A downgrade and a mixed-version pair are refused | **Yes.** It closes cases 1, 2, 4 and 6 and the faults that span two flushes, with no extra I/O |
| D02-2 | Cover U-a and U-b in a non-degraded replicated group with rule PY (5.3), as a direction, with its own design slice before code | **Yes** |
| D02-3 | For a single copy, including degraded windows: measure the mirror and the seal on the R640. Adopt the cheaper one that meets both 10% limits, with no flag. If neither does, record the single-copy residual as an explicit, owner-accepted scope of G-14(b) | **Yes.** This keeps the frozen rule that performance alone cannot weaken G-14(b): the residual is a scope decision for cody, not a performance waiver |
| D02-4 | Build the four-slot superblock record (5.4) and refuse unknown formats (R-32) in the same format bump | **Yes** |
| D02-5 | Retire K2 and defer R-CHAIN, as in 5.5 | **Yes** |
| D02-6 | Record AFR-R-50 (spare adoption) in the register and fix it with D02-1 | **Yes** |

O-FLOOR is not touched. Frames add no ordering between checkpoint, floor and reclaim (INF), so it stays open.

## 10. Codex's requirements

| Requirement | Where |
|---|---|
| acknowledged writes survive recovery, or recovery explicitly refuses | 5.2 for every case except U-a and U-b; 5.3 for those two |
| completely missing or zeroed WAL flushes are detectable | middle flushes: 5.2 (B4, B8). The newest flush: 5.3, by peer, mirror or seal, or else the stated residual (D02-3) |
| metadata rollback is addressed | 5.4 |
| overhead is measured on the R640 | section 8: the card follows design approval and cody's go |
| the design informs both C++ and Rust | one byte format and one rule for both; Rust's `MAX_FLUSH` check stays |

## 11. Unresolved

- Whether the mirror or the seal meets both 10% limits: needs the measurement.
- Rule PY's details:
  - how the restarting primary learns the standby is ahead before its first append;
  - how it interacts with the witness;
  - the failover cost of B16;
  - a durable record of whether the standby was in sync.
- B11: any future in-place truncation needs the step that voids frames.
- U-a and U-b on a single copy, if neither the mirror nor the seal is adopted.
- Whether case 6's disk state is reachable in practice: the rollover-then-crash sequence was not run.
- FM-9 (a lying device), and power-loss protection on the R640's SSD.
- O-FLOOR (model M-1), and the November items not listed in 5.5: Y4, Y6c-2, Y9-T, E30, E31.
