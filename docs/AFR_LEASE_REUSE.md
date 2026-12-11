# ObjectID reuse after refused creates (U-5 residual, AFR-R-34)

Status: **PROPOSED**. Investigation and one recommendation. No engine, format or contract change is made here; the
reproducers are test and experiment files only. C++ is pinned for B1 and untouched.

Scope: item 4 of cody's 2026-12-11 review (the residual ObjectID lease problem left open by PR #257). AFR-R-33 and
U-7 are other threads; U-7 appears only where it touches this item (section 5).

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-RUN (ran it here), FACT-SRC (read in this repository's source),
FACT-EXT (read in another project's primary source), INF (inferred), HYP (untested guess).

## 0. Disposition (Codex format)

| Field | Content |
|---|---|
| Severity | **HIGH** for the class, because one reproduced history needs no fault at all (C3, C4: a sync HA pair without a control plane, a primary restart, a refused create, a failover). For conforming clients the refused-create cases (C1-C6) are **MEDIUM**: `docs/S1_ADMISSION.md` already tells clients to ignore the ID of a non-OK answer, so the reissued ID aliases nothing they kept. C7-C9 (an **acknowledged** ID reissued after a failover that lost its create) are **HIGH**: the client's ID then names someone else's object instead of returning `E_NOT_FOUND`. C8 needs only the default sync configuration (ungated degrade) and a promotion of the stale standby |
| Verified (ran) | Rust: C1, C2 reproduce, 3 of 3 runs each. C++: C1-C9 reproduce, 3 of 3 runs each; controls K1-K3 do not. C8 and C9 were found by an independent falsification review and then added to the repro. Section 2 |
| Verified (read) | where each engine mints, reserves and rebases leases; that a crash during the superblock write cannot cause reuse; that `E_FENCED`, `E_OVERLOADED` and a refused replay of a sequenced create carry a minted ID (section 3) |
| Inference, not run | the in-doubt `E_FENCED` create case (H8); double faults (H10′); a lost checkpoint-commit write refusing rather than reusing (H9); that lease blocks also exclude C7-C9 (K2 shows the mechanism for C3 only) |
| Required action | Recommendation M1 (section 6): **a create answer carries a non-null ObjectID only with status OK**. Every other status carries the null ID. Plus PROPOSED wording that "never reused" means never reissued after being returned in an OK answer, and C7-C9 recorded as a consequence of losing the create on the node that takes over, which control-plane lease blocks already exclude |
| Owner / lane | contract wording: cody (with Codex review). Rust change: a small defect slice in the Rust lane, after cody's yes. C++ change: after B1 closes, or by explicit authorization (pinned) |
| Verification | the three Rust tests (two now `#[ignore]`) rewritten to the M1 rule; C++ repro C1-C6 must show null IDs on refusals and K1-K3 stay distinct; the Rust/C++ differential test updated (both null) or the difference classified while only Rust has it; three-way review |
| Dependencies | none on D-02, D-06 or R-23 for M1. R-23 (metadata rollback for term and epoch) stays open and is not closed by this. U-7: independent, compatible (section 5) |
| Decision for cody | (1) Adopt M1 as the contract direction (yes/no). (2) Accept that "never reused" applies to IDs returned in OK answers or held in object state, not to IDs consumed by refused creates. (3) Record C7-C9 with the histories that already lose an acknowledged create (async replication, promotion of a standby outside the in-sync set including after an ungated degrade, a media fault on the surviving copy) rather than add a mechanism; lease blocks remain the way to exclude the reissue |

## 1. What the corpus already says

- Spec section 1 (rev 22) [FACT-SRC]: an ObjectID "is unique forever, never reused"; the entry shard mints; "a failed
  create leaves a gap in the sequence, which is harmless"; C12: "New mint leases are durable before READY, so IDs are
  never minted twice."
- `docs/CORE_CONTRACTS.md` section 1: never reused across restart, failover, migration and restore.
- AFR-G-01 (never reused within a space) and AFR-G-02 (leases never issued twice, including after a superblock copy is
  lost) are PARTIAL; G-02 is `KD` until AFR-R-23 is resolved (`docs/SNC_GUARANTEES.md`).
- AFR-R-23: the superblock silently falls back to its older copy; UNRESOLVED; lease and term regression.
- `docs/S1_ADMISSION.md` (section 9): "A refused create still uses up its minted ID, and the answer carries that ID
  for an object that does not exist. IDs are never reused, so this is safe; clients must ignore the ID of a non-OK
  answer." The premise "never reused" is what this document shows to be false.
- `rust/README.md` D-2: that a refusal reports the minted ID "is not specified: specification gap".
- The D-02 crash design's four-slot node record (`docs/AFR_001_D02_CRASH_DESIGN.md` section 2, design direction
  under HOLD) covers one lost or damaged metadata write (FM-3) for every node field, the lease included; a file-level
  rollback stays R-23 (`docs/AFR_001_DURABILITY_CONTRACT.md` FM-8).
- `docs/CONTROL_PLANE.md` section 11: with lease blocks, "a promotion always takes a fresh one", because a standby's
  superblock knows nothing of its primary's block. Without a control plane, leases come from the space's own counter.

## 2. Reproductions [FACT-RUN]

Rust: `rust/tests/lease_reuse.rs`, run with `cargo test --release --test lease_reuse -- --include-ignored`
(`experiments/afr_lease_reuse/rust_output.txt`). C++: `experiments/afr_lease_reuse/repro.cpp`, linked against
`libsnc_core.a` built from this tree at `0948576`, C++ engine unchanged; three full runs in
`experiments/afr_lease_reuse/output.txt`. Every case is deterministic: same result in 3 of 3 runs.

In each case a create is refused (short arguments, `BAD_ARGS`) and its answer reports ID X; later a successful create
gets ID Y.

| Case | History | Rust | C++ |
|---|---|---|---|
| C1 | newest superblock copy damaged (CRC fails), older copy used | **Y = X** | **Y = X** |
| C2 | the lease reservation's superblock write is lost (that copy holds its old bytes; both copies CRC-valid) | **Y = X** | **Y = X** |
| C3 | no fault: sync primary + standby, no control plane; the primary restarts, its new lease sees only a refused create; the standby's directory is started as the primary | n/a (no replication) | **Y = X** |
| C4 | as C3, promoted in place (`Engine::promote`, the witness `PROMOTE` path) | n/a | **Y = X** |
| C5 | C1 with control-plane lease blocks | n/a | **Y = X** |
| C6 | C2 with control-plane lease blocks | n/a | **Y = X** |
| C7 | async replica down while the restarted primary **acknowledges** a create; then failover by restart | n/a | **Y = X** (an OK-acknowledged ID) |
| C8 | sync replica down, the restarted primary degrades after `replica_timeout_ms` 200 (`replica_degrade_gated` off, the default, `snc.h:422`) and **acknowledges** a create; then failover by restart | n/a | **Y = X** (OK ID) |
| C9 | sync: the restarted primary's create is replicated and **acknowledged**, then the standby's WAL segment loses that write (one lost write, FM-3); failover by restart | n/a | **Y = X** (OK ID) |
| K1 | control: as C3, but the create succeeds (replicated) | — | distinct |
| K2 | control: as C3, with lease blocks | — | distinct |
| K3 | control: as C2, but the create succeeds | — | distinct |
| control | Rust: refused create, clean restart | distinct | — |

Notes:
- C++ writes two superblock generations on the first start of a new directory (the lease, then the commit of the
  fresh directory's checkpoint, `active_ckpt` 1, `engine.cpp:1250-1255`) and one on every later start, so C1 in C++
  needs one restart before the refused create. Rust writes one at `init` and one per open. [FACT-RUN, superblock
  dump; corrected after review B]
- C1 flips a byte in the unused tail of the C++ copy (offset 200), so the damaged copy's fields cannot equal the older
  copy's; an earlier version flipped `next_lease`, which made the damaged and older copies agree (review B).
- The Rust control in this file only shows a fresh lease per open. The control that matters (a successful create in
  the lost lease, then damage) is `rust/tests/shard.rs:252` from PR #257.
- The lease blocks in C5, C6 and K2 come from a stand-in for the control plane's `leases` machine
  (`Engine::Config::lease_blocks`, disjoint 2^16 blocks from 2^32), as `tests/test_lifecycle.cpp` does. The real
  witness quorum was not run.

## 3. How the pieces relate [FACT-SRC unless marked]

| Piece | Rust | C++ |
|---|---|---|
| Durable lease reservation | `Shard::open_with`: `next_lease += 1`, superblock written and synced before the first mint (`shard.rs:178-189`) | startup step 7: `next_lease += n`, superblock committed before any shard mints (`engine.cpp:1062-1074`); a block taken first when clustered |
| Superblock generations | two copies alternate; the valid copy with the highest generation wins (`space.rs`) | same (`storage.cpp:210-241`) |
| Crash during the superblock write | the new copy is torn, the old one wins, and nothing was minted from the new lease yet: **no reuse** [INF from the order; the Rust control test is the clean-restart half] | same |
| ID issuance | entry shard mints before validation; a refused create's answer carries the ID (`shard.rs:278-298`) | same; also `E_OVERLOADED` from the pending budget (`shard.cpp:345-352`), `E_FENCED` for a create waiting on its standby (`shard.cpp:2157-2166`, the waiter keeps `r.id`), and a refused replay of a sequenced create, which keeps the not-yet-durable create's ID (`shard.cpp:330-342`, `:1197`; review A) |
| WAL evidence of a lease | only records: a create, update or delete of an object minted from it. A refused create writes nothing | same |
| Recovery rebase | `next_lease = max(next_lease, max WAL lease + 1)` (`shard.rs:120-131`, PR #257) | after replay, if any installed lease ≥ the reserved base and no block: rebase to `max_seen + 1` (`engine.cpp:1212-1227`); `max_lease_seen_` is raised only in `install` (`shard.cpp:1782`) |
| Promotion | none | `base = max(standby's next_lease, max_seen + 1)` without blocks; a fresh block with blocks (`engine.cpp:1390-1406`) |
| Checkpoint | none (no reclaim, U-4) | raises `next_lease` to `max_seen + 1` before reclaim when there is no block (`engine.cpp:1525-1534`) |
| Seed | none | copies the primary's `next_lease` at seed time (`seed.cpp:131`, `:269`) |
| Replication of reservations | none | none: frames carry records and read leases only (`replication.h:41-46`) |

The gap in one sentence [INF]: a lease is protected after a fault only by evidence that survives the fault, and a
refused create leaves none (nor, on the standby, a create it never received or lost). The superblock is that evidence until it rolls back (C1, C2, C5, C6); a standby never had
it (C3, C4, C7, C8), or lost it with the write (C9).

## 4. Every supported history that can reissue a previously issued ID

"Issued" here means returned to a client in any answer. "Supported" means inside the fault model of
`docs/AFR_001_DURABILITY_CONTRACT.md` section 1 (crashes, one media fault per node, covered failover).

| # | History | Reissues an ID returned in a non-OK answer? | Reissues an ID returned in an OK answer? | Evidence |
|---|---|---|---|---|
| H1 | crash or clean restart, no fault | no | no | FACT-RUN (Rust control; C++ leases advance per start) |
| H2 | one damaged newest superblock copy (FM-5), or an unknown-format newest copy (AFR-R-32) | **yes** | no: the WAL holds the create (K3 by the lost-write route; PR #257 test for Rust) | FACT-RUN C1, C5; R-32 by INF (same skip path, `storage.cpp:219-222`) |
| H3 | one lost superblock write (FM-3) | **yes** | no | FACT-RUN C2, C6, K3 |
| H4 | sync failover without a control plane, inside the in-sync set, after any primary restart since the standby's last seed or start | **yes**, with no fault | no: while not degraded, a create is answered only after the standby acknowledged it | FACT-RUN C3, C4, K1 |
| H5 | sync failover with lease blocks | no | no | FACT-RUN K2 |
| H6 | async failover, or promotion of a standby outside the in-sync set, including after an ungated sync degrade (accepted loss: `docs/CORE_CONTRACTS.md` section 9, AFR-G-35) | yes | **yes** without blocks: the lost create's ID now names a new object | FACT-RUN C7, C8. With blocks: INF (the promotion takes a fresh block regardless of sync mode) |
| H6′ | sync failover after a media fault on the surviving copy removed an acknowledged create (outside the group budget: `docs/AFR_001_DURABILITY_CONTRACT.md` FM-10) | yes | **yes**: recovery reads the missing tail as never written (`storage.cpp:393-411`) and the rebase sees only surviving records | FACT-RUN C9 (review A) |
| H7 | reseed of a standby, then H4 | as H4 | as H4 | INF (seed copies `next_lease` once) |
| H8 | in-doubt create: `E_FENCED` answered for a create the new primary never received, after a primary restart | **yes** | — | INF from `shard.cpp:2157-2166` and H4; not run |
| H9 | C++: the checkpoint commit's own superblock write is lost after the old checkpoint was reclaimed | no | no: the older copy names a reclaimed checkpoint and startup stops (`storage_fatal`, `engine.cpp:1036-1039`) | INF, not run (corrected after review A) |
| H10 | D-02 / U-1 silent tail loss of an acknowledged create on a node that keeps serving from its own superblock | no | no: that superblock still covers the lease. On a standby that is then promoted, see H6′ | INF |
| H10′ | D-02 tail loss **and** a superblock rollback (two media faults, outside the budget), or FM-9 (lying flush), or a restored file set (FM-8 file level, VM snapshot) | yes | **yes** | INF; outside the fault model |

## 5. Interaction with U-7

U-7 proposes that a refusal depending on mutable object state waits for durability, while stateless request
validation answers at once. Create refusals are stateless in both engines (the create's `validate` sees a zeroed
payload and the arguments only), so under U-7 they would still answer at once. Waiting would not help anyway: the lease
behind the ID is already durable when it is minted; what is lost is the superblock copy or the node that holds it.
**So U-7's direction neither closes nor conflicts with this gap [INF].** M1 answers the question U-7 raises for
creates: a refused create should not expose a minted ID at all.

## 6. Options and the recommendation

| | Mechanism | Closes | Leaves | Format / contract | Verdict |
|---|---|---|---|---|---|
| **M1** | a create answer carries the minted ID only with status OK; every non-OK create answer carries the null ID | every refused or in-doubt case: H2, H3, H4, H7, H8 (C1-C6) | H6, H6′ (C7-C9), H10′ | none on disk or wire (the field stays; its value is null). Contract: makes S1_ADMISSION's "clients must ignore" true by construction and defines "issued" | **recommended** |
| M2 | recovery mints from `max(next_lease, max WAL lease + 1) + K`, K ≥ the leases one superblock generation can reserve (FoundationDB's recovery version jump, 7.2) | H2, H3 (C1, C2, C5, C6) | H4, H6, H6′, H7, H8: the number of unreplicated primary restarts has no bound | none; but its proof needs a bound for every superblock writer, and it duplicates the four-slot record for one field | no |
| M3 | log or replicate each lease reservation (a WAL record before minting, or the lease in the replication hello) | H2-H4, H7, H8 | H6, H6′, H10′ | WAL or wire format change | excluded (no format change) |
| M4 | require control-plane lease blocks for every replicated group | H4, H6, H6′, H7, H8 (K2; C7-C9 by INF) | H2, H3 (C5, C6) | deployment rule; witness-only pairs would need the `leases` machine | not now; already available, and the way to exclude C7-C9 |
| M5 | the four-slot node record (D-02 design direction) | H2, H3 for every metadata field | H4, H6-H8 | format change, under HOLD | stays the R-23 answer for term and epoch; not needed for IDs once M1 holds |
| M6 | refused creates wait for durability (U-7 style) | nothing (section 5) | all | — | no |
| M7 | validate before minting | the local refused case only | remote creates (the owner is found from the minted ID's hash), `E_OVERLOADED`, `E_FENCED` | conflicts with spec section 1 (the entry shard mints); Rust tried it and was classed a defect (README D-2) | no |

**Recommendation: M1, and nothing else new.**

Why it is enough for every ID a client may keep [INF; each premise FACT-SRC as cited]:
1. An OK create answer is released only after its record is durable locally (Rust `create` always waits on its LSN,
   `shard.rs:296-298`; C++ "creates are always durable before completing", `shard.cpp:784`), and under sync
   replication, while not degraded, only after the standby acknowledged it.
2. Recovery and promotion mint above every lease found in recovered or replicated records (section 3, rebase rows).
3. That record stays as evidence until a superblock covering its lease is durable: Rust never reclaims; C++ raises
   `next_lease` before a checkpoint reclaims.
4. Hence, as long as the node that recovers or takes over still holds the create's record, an ID returned in an OK
   answer is never minted again (K1, K3 are the run checks of the two routes), and with M1 no other ID is ever
   returned. Put the other way: an OK ID can be reissued only where its acknowledged create is itself lost on that
   node, which the contract already counts as loss (H6, H6′).

What M1 does not cover, stated as residuals:
- **H6, H6′ / C7-C9** (a failover that loses an acknowledged create, without lease blocks): the lost create's ID can
  be reissued. C8 needs only the default ungated sync degrade and a promotion of the stale standby. Proposed: recorded
  with those loss histories, with lease blocks named as the existing exclusion.
- **H10′** (double faults, lying flush, file-set restore): outside the fault model, like the rest of R-23 and FM-9.
- Unsequenced in-doubt creates (`E_FENCED`) can no longer be checked by reading the returned ID. Checking that way is
  unsafe today (H8); sequenced creates resolve through their session replay.
- The superblock rollback itself (term and epoch, R-23) is untouched.

Cost [INF]: one field set to null on non-OK create answers in each engine; no I/O, no wait. No measurement needed
beyond the existing suites.

PROPOSED contract wording (not applied):
- Spec section 1, after "A failed create leaves a gap": "A create answer carries the new ObjectID only when its
  status is OK; any other status carries the null ID. The minted ID is consumed and is never returned to anyone."
- `docs/CORE_CONTRACTS.md` section 1, ObjectID row, and AFR-G-01: "never reissued once returned in an OK answer or
  held in object state, deleted or not". AFR-G-02 keeps leases as the mechanism, not the guarantee.
- `docs/S1_ADMISSION.md` section 9: "the answer carries the null ID" replaces "carries that ID ... clients must ignore".
- Under the accepted-loss rows (async, promotion outside the in-sync set, ungated degrade) and FM-10: "IDs of lost
  acknowledged creates may be reissued unless the group mints from control-plane lease blocks."

## 7. Prior art (primary sources)

1. **PostgreSQL sequences** [FACT-EXT, `postgres/postgres` tag `REL_17_2`]. `nextval` WAL-logs 32 values ahead
   (`src/backend/commands/sequence.c:53-58`, `:700-727`) and the record is flushed only by a committing transaction
   ("acquire an xid, so this transaction's commit will trigger a WAL flush and wait for syncrep", `:798-800`). The
   documentation states the consequence plainly: if the cluster crashes before the transaction that called `nextval`
   commits, "it is uncertain whether the sequence will have its original or updated state after the cluster
   restarts ... if you wish to use a sequence value for persistent outside-the-database purposes, make sure that the
   `nextval` call has been committed" (`doc/src/sgml/func.sgml:19610-19619`). Values of aborted transactions are never
   reclaimed but are not promised unique either. **Take:** a value handed out by work that did not commit is not a
   durable identity; PostgreSQL documents the reuse, M1 removes the exposure.
2. **FoundationDB recovery** [FACT-EXT, `apple/foundationdb` tag `7.3.43`, `fdbserver/ClusterRecovery.actor.cpp:1138-1158`].
   A new epoch starts at `lastEpochEnd + MAX_VERSIONS_IN_FLIGHT`: a skip-ahead that is sound because proxies can never
   run more than that far ahead of the durable log. **Take:** M2 works only with such a bound; SNC has one for a single
   superblock write but none for unreplicated primary restarts.
3. **Kafka producer IDs** [FACT-EXT, `apache/kafka` tag `3.7.0`,
   `server-common/.../ProducerIdsBlock.java`]: brokers claim IDs from blocks allocated through the controller.
   **Take:** the same design as SNC's control-plane lease blocks (M4), which is why K2 passes.
4. **etcd ID generator** [FACT-EXT, `etcd-io/etcd` tag `v3.5.17`, `pkg/idutil/id.go:32-56`]: member ID + a 5-byte
   millisecond timestamp + a counter; uniqueness across restarts rests on the clock not going back. **Take:** rejected
   for SNC (AFR-G-46: no safety property depends on clocks).
5. **MongoDB ObjectId** [FACT-EXT, `mongodb/mongo` tag `r7.0.14`, `src/mongo/bson/oid.h:77`, `:207-209`]: timestamp + a
   5-byte per-process random value + a counter. **Take:** probabilistic; SNC's format and C12 chose determinism
   (spec D4 rejected random IDs).

Nothing here was copied; the comparison only checks which class each mechanism belongs to.

## 8. What was run and what was read

- Two independent falsification reviews (Opus subagents, briefed to break the claims, not the conclusion): review A
  attacked M1's sufficiency and found C8, C9, the refused-replay path and the H9 wording; review B attacked the
  reproducers, reran them (3 of 3), and found the C1 byte overlap and the wrong first-start reason. All are fixed above.
- Ran: the Rust tests (3 tests, 2 fail as expected while ignored-by-default; `cargo fmt --check` and `cargo clippy
  --all-targets --release -D warnings` clean; the default `cargo test` skips the two ignored tests); the C++ repro,
  three full runs; a superblock dump of C++ generations per start. All `/tmp/snc-*` directories removed after the runs.
- Read: the sources cited in sections 3, 4 and 6; the prior-art sources in section 7.
- Not run: the real control-plane quorum (a stand-in supplied the blocks); C4 or C7-C9 with lease blocks; H8
  (in-doubt `E_FENCED`); H9; a slot move in an Engine configured with `cluster` but no `lease_blocks` (review A:
  nothing refuses that configuration, but the shipped server sets blocks whenever slots can move, `tools/control.h:247`;
  UNRESOLVED); any R640 work.
