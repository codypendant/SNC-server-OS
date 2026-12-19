# ObjectID reuse after refused creates (U-5 residual, AFR-R-34)

Status: M1 and L1 **ACCEPTED AS DESIGN DIRECTION** by cody 2026-12-11, nothing frozen
(`docs/handoff/PR260_Owner_Decision.md`); AFR-G-01 not yet verified. Rust applies M1. The text below is revision 3
(after Codex's final-head re-review: HOLD, finding ID-B), as approved: two separate decisions, one recommendation
each; it made no engine, format or contract change, and C++ stays pinned for B1.

Revision 2 withdraws revision 1's proposal to record C7-C9 with the existing data-loss histories. An acknowledged ID
that later names a different object is identity aliasing, not loss, and the original non-reuse guarantee stays as it
is (Codex, ID-A).

Revision 3 answers ID-B. The WAL check proposed in revision 2, L1(b), is withdrawn for replicated groups: it cannot be
made sufficient, because the evidence it reads may never reach the node (C7-C9) or may be reclaimed. The lease
authority becomes the only source of non-reuse there: **every start as primary and every promotion mints only from a
block the authority has just given** (section 7.4, with a proof and an emulation run against the unchanged engine).
Architectural acceptance and implementation verification stay separate: no mechanism is built, AFR-G-01 is not
verified, and **B3d stays UNRESOLVED** until an implementation passes the test that reproduced it (obligation I-1).

Since then: rev 3 merged as docs (40980e3); cody's "Yes." makes M1 and L1 design directions
(`docs/handoff/PR260_Owner_Decision.md`). The C++ implementation of L1 and its tests are in section 7.6 (held until
B1 closes).

Scope: item 4 of cody's 2026-12-11 review (the residual ObjectID lease problem left open by PR #257). AFR-R-33 and
U-7 are other threads; U-7 appears only where it touches this item (section 5).

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-RUN (ran it here), FACT-SRC (read in this repository's source),
FACT-EXT (read in another project's primary source), INF (inferred), HYP (untested guess).

## 0. Disposition (Codex format)

Two decisions, kept apart as Codex asked.

| Field | Decision 1: what a non-OK create answer carries | Decision 2: uniqueness of acknowledged IDs across failover and metadata rollback |
|---|---|---|
| Severity | MEDIUM for conforming clients (`docs/S1_ADMISSION.md` already tells them to ignore a non-OK answer's ID); HIGH as a class, because C3 and C4 need no fault | **HIGH**: an ID returned with OK later names a different object (C7-C9, B3d). Identity aliasing, distinct from loss. B3d stays UNRESOLVED |
| Verified (ran) | Rust C1, C2; C++ C1-C6, each 3 of 3 runs; controls K1, K3 distinct | C++ C7-C9 reissue OK IDs without lease blocks; with lease blocks B4, B7, B8, B9 are distinct; **new:** inside a lease block a lost superblock write makes the restart abort on "minted twice" (B3) or silently re-mint the ID of a deleted acknowledged object (B3d), while the same history without blocks is safe (K3, K3d). Real witness quorum: `tests/test_control.py` passes on this tree (the promoted member gets a fresh, disjoint block). **Rev 3:** the proposed rule emulated on the unchanged engine (blocks of exactly the shard count): L3, L3d, L4-L9, P2, E1 distinct; authority unreachable: start (A1) and promotion (A2) refused. Each 3 of 3 runs |
| Verified (read) | every path that returns a minted ID on a non-OK answer (section 3) | the rebase is skipped inside a block (`engine.cpp:1223`); every promotion takes a fresh block when blocks are configured (`engine.cpp:1370-1406`); `snc_witness` always runs the `leases` machine (`snc_witness.cpp:244-273`), but `snc_server` asks for blocks only with `--control` (`tools/control.h:247`); `--witness` gates the degrade (`snc_server.cpp:630`) |
| Inference, not run | H8 (in-doubt `E_FENCED`, same mechanism as C3) | the B cases used a stand-in for the `leases` machine; the real quorum was run only through `test_control.py` |
| Recommendation | **M1**: a create answer carries a non-null ObjectID only with status OK | **L1, the lease authority as the only source of non-reuse** (sections 7.2, 7.4): (a) every replicated group mints only from blocks given by its witness quorum's `leases` machine; (b) every start as primary and every promotion takes a fresh block before its first mint, and fails if it cannot get one; (c) a replicated group with no lease authority is refused. No local evidence (superblock, WAL, checkpoint) is consulted for it |
| Owner / lane | cody (contract direction), Codex review; Rust change in the Rust lane; C++ after B1 closes or by explicit authorization | same |
| Verification | the ignored Rust tests (expected-failure evidence today) rewritten to the M1 rule; C++ C1-C6 show null IDs on refusals; K1-K3 stay distinct; differential test updated | obligations I-1 to I-5 (section 7.4): B3, B3d, C1-C9 and P2 rerun against the implementation, distinct and no abort; A1, A2 refused; preserved C1-C9 and controls |
| Dependencies | none; independent of U-7 (section 5) | none on D-02 or D-06; R-23 (term and epoch rollback) stays open. Interacts with m = 2 and G-31 conformance (section 6) |
| Cost | one field set to null | one Paxos round per start as primary and per promotion; a primary cannot start, and a standby cannot be promoted, while the witness quorum is unreachable; the lease space lasts more than 2^50 starts at 4 shards |
| Decision for cody | adopt M1 (yes/no) | adopt L1 (revision 3) as the direction (yes/no); keep AFR-G-01 unweakened and unverified until I-1 to I-5 pass |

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
(`experiments/afr_lease_reuse/rust_output.txt`). Its two `#[ignore]` tests are **expected-failure evidence**: they
assert the guarantee and fail today; they are not proof of a correction. C++: `experiments/afr_lease_reuse/repro.cpp`,
linked against `libsnc_core.a` built from this tree at `0948576`, C++ engine unchanged; three full runs in
`experiments/afr_lease_reuse/output.txt`. Every case gave the same result in 3 of 3 runs.

In the C cases a create is refused (short arguments, `BAD_ARGS`) and its answer reports ID X, except C7-C9, where X
comes from an **OK** answer; later a successful create gets ID Y.

| Case | History | Rust | C++ |
|---|---|---|---|
| C1 | newest superblock copy damaged (CRC fails), older copy used | **Y = X** | **Y = X** |
| C2 | the lease reservation's superblock write is lost (that copy holds its old bytes; both copies CRC-valid) | **Y = X** | **Y = X** |
| C3 | no fault: sync primary + standby, no lease authority; the primary restarts, its new lease sees only a refused create; the standby's directory is started as the primary | n/a (no replication) | **Y = X** |
| C4 | as C3, promoted in place (`Engine::promote`, the witness `PROMOTE` path) | n/a | **Y = X** |
| C5 | C1 with lease blocks | n/a | **Y = X** |
| C6 | C2 with lease blocks | n/a | **Y = X** |
| C7 | async replica down while the restarted primary **acknowledges** a create; then failover by restart | n/a | **Y = X** (OK ID) |
| C8 | sync replica down, the restarted primary degrades after `replica_timeout_ms` 200 (`replica_degrade_gated` off, the default without `--witness`, `snc.h:422`) and **acknowledges** a create; then failover by restart | n/a | **Y = X** (OK ID) |
| C9 | sync: the restarted primary's create is replicated and **acknowledged**, then the standby's WAL segment loses that write (one lost write, FM-3); failover by restart | n/a | **Y = X** (OK ID) |
| K1 | control: as C3, but the create succeeds (replicated) | — | distinct |
| K2 | control: as C3, with lease blocks | — | distinct |
| K3 | control: as C2, but the create succeeds (OK ID in the lost lease) | — | distinct |
| K3d | control: as K3, the object then deleted before the fault | — | distinct |
| B4 | C4 with lease blocks | — | distinct |
| B7 | C7 with lease blocks | — | distinct |
| B8 | C8 with lease blocks | — | distinct |
| B9 | C9 with lease blocks | — | distinct |
| B3 | K3 with lease blocks | — | **the first create after the restart aborts the node** (`ObjectID minted twice`, the duplicate check at `shard.cpp:732-735`) |
| B3d | K3d with lease blocks | — | **Y = X**: the ID of a deleted, acknowledged object is minted again, so a stale handle that must answer `E_NOT_FOUND` (spec section 1) names a new object |
| P1 | promotion in place, the new primary acknowledges Y1, the promotion's superblock commit is lost, restart as primary (the role file says primary) mints Y2; lease blocks | — | distinct |
| P0 | control: P1 without blocks | — | distinct |
| E0 | control: an acknowledged object deleted, then the node's whole directory replaced by a fresh one of the same space; no blocks | — | **Y = X** (only local evidence existed) |
| L5, L6, L3, L3d, L4, L7, L8, L9 | as C5, C6, B3, B3d, C4, C7, C8, C9, with the proposed rule emulated: blocks of exactly the shard count, so every start as primary and every promotion takes a fresh block (section 7.4) | — | distinct, no abort |
| P2 | P1 with the rule emulated | — | distinct |
| E1 | E0 with the rule emulated | — | distinct |
| A1 | the authority unreachable when a node starts as primary | — | start refused: "no mint lease block from the control plane" |
| A2 | the authority unreachable at promotion | — | promotion refused, nothing changed |
| control | Rust: refused create, clean restart | distinct | — |

Notes:
- C++ writes two superblock generations on the first start of a new directory (the lease, then the commit of the
  fresh directory's checkpoint, `active_ckpt` 1, `engine.cpp:1250-1255`) and one on every later start, so C1 in C++
  needs one restart before the refused create. Rust writes one at `init` and one per open. [FACT-RUN, superblock
  dump; corrected after review B]
- C1 flips a byte in the unused tail of the C++ copy (offset 200), so the damaged copy's fields cannot equal the older
  copy's (review B).
- The Rust control in this file only shows a fresh lease per open. The control that matters (a successful create in
  the lost lease, then damage) is `rust/tests/shard.rs:252` from PR #257.
- The lease blocks in C5, C6, K2 and the B cases come from a stand-in for the `leases` machine
  (`Engine::Config::lease_blocks`, disjoint 2^16 blocks from 2^32), as `tests/test_lifecycle.cpp` does. The real
  quorum: `tests/test_control.py` (three `snc_witness`, real `snc_server` nodes) passes on this tree; group 1's
  promoted standby took the fresh block (4295098368, 4295163904), disjoint from both earlier blocks. That test does
  not create objects, so it shows the block mechanism, not an ID comparison.
- H8 (an in-doubt `E_FENCED` create) was not run: it needs a fault that withholds one replication frame, which the
  existing test tools do not provide for the replication stream (`tests/link_proxy.h` parses node-link frames). Its
  mechanism is C3's, and decision 1 covers it.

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
refused create leaves none (nor, on the standby, a create it never received or lost). The superblock is that
evidence until it rolls back (C1, C2, C5, C6); a standby never had it (C3, C4, C7, C8), or lost it with the write
(C9). Inside a lease block, C++ recovery ignores even the WAL's evidence: the rebase runs only when `lease_hi == 0`
(`engine.cpp:1223`, "A block is disjoint from every lease anyone else was given"), true of other nodes' leases but
not of the node's own (B3, B3d).

## 4. Every supported history that can reissue a previously issued ID

"Issued" means returned to a client in any answer. "Supported" means inside the fault model of
`docs/AFR_001_DURABILITY_CONTRACT.md` section 1 (crashes, one media fault per node, covered failover), plus the weaker
configurations a contract names (async, m = 1, operator promotion outside the in-sync set).

| # | History | Non-OK ID reissued? | OK ID reissued, no blocks | OK ID reissued, with blocks | Evidence |
|---|---|---|---|---|---|
| H1 | crash or clean restart, no fault | no | no | no | FACT-RUN (Rust control; C++ leases advance per start) |
| H2 | one damaged newest superblock copy (FM-5), or an unknown-format newest copy (AFR-R-32) | **yes** | no: the WAL rebase covers it | **abort or yes** (as H3) | FACT-RUN C1, C5; R-32 by INF (`storage.cpp:219-222`) |
| H3 | one lost superblock write (FM-3) | **yes** | no | **abort (B3), or yes after a delete (B3d)** | FACT-RUN C2, C6, K3, K3d, B3, B3d |
| H4 | sync failover inside the in-sync set, after a primary restart since the standby's last seed or start | **yes**, no fault | no | no | FACT-RUN C3, C4, K1, K2, B4 |
| H5 | async failover; promotion outside the in-sync set, including after an ungated sync degrade (named weaker configurations, `docs/CORE_CONTRACTS.md` section 9, AFR-G-31, AFR-G-35) | yes | **yes** | no | FACT-RUN C7, C8, B7, B8 |
| H6 | sync failover after a media fault on the surviving copy removed an acknowledged create (FM-10: outside the group budget) | yes | **yes** | no | FACT-RUN C9, B9 (review A found C9) |
| H7 | reseed of a standby, then H4 | as H4 | as H4 | as H4 | INF (seed copies `next_lease` once) |
| H8 | in-doubt create: `E_FENCED` for a create the new primary never received | **yes** | — | — | INF, not run (section 2 notes) |
| H9 | C++: the checkpoint commit's own superblock write lost after the old checkpoint was reclaimed | no | no | no | INF: startup stops (`engine.cpp:1036-1039`) |
| H10 | D-02 / U-1 silent tail loss of an acknowledged create on a node that keeps its own superblock | no | no | as H3 if its superblock also rolls back | INF |
| H11 | two media faults, FM-9 (lying flush), a restored file set or VM snapshot | yes | yes | yes, if the restore predates the block | INF; outside the fault model |

## 5. Interaction with U-7

U-7 proposes that a refusal depending on mutable object state waits for durability, while stateless request
validation answers at once. Create refusals are stateless in both engines (the create's `validate` sees a zeroed
payload and the arguments only), so under U-7 they would still answer at once. Waiting would not help anyway: the lease
behind the ID is already durable when it is minted; what is lost is the superblock copy or the node that holds it.
**So U-7's direction neither closes nor conflicts with this gap [INF].** Decision 1 (M1) answers the question U-7 raises for
creates: a refused create should not expose a minted ID at all.

## 6. Is C8 only a conformance gap?

Owner decisions on record [FACT-SRC]:
- **m = 2 is the default** (`docs/handoff/PR148_Owner_Decisions.md` section 3): with fewer than two durable copies, new
  writes are refused or wait; m = 1 only by an explicit per-group setting; one-copy acknowledgements are LOCAL_DURABLE.
- **AFR-G-31**: "sync without witnesses and a non-zero degrade timeout" MUST be refused at start-up unless the operator
  explicitly accepts the named weaker guarantee.
- **AFR-G-35**: a promotion outside the in-sync set can lose acknowledged writes and requires an explicit
  acknowledgement; a degraded, restarted primary is re-promoted by the witness to a new term (PR #148, D-01).

The C++ engine does not conform [FACT-SRC]: `snc_server` accepts `--replica-timeout-ms N` without `--witness` and then
degrades unilaterally (`replica_degrade_gated` false, `snc.h:422`), acknowledging with one copy. With `--witness` the
degrade needs a grant (`snc_server.cpp:630`) and the witnesses do not promote a NOT READY standby
(`docs/SYNC_READINESS.md`), so C8's promotion would not happen automatically.

**So in a conforming default group C8 cannot occur**: the write in C8 would wait or be refused, and no OK would exist
[INF]. But C8 comes back, conforming, in every configuration the contract allows by explicit choice: m = 1, async
(C7), or an operator promotion outside the in-sync set. Those choices accept **loss**; nothing in them accepts
**aliasing** (Codex, ID-A). And C9 needs no configuration choice at all, only a media fault on the survivor. Fixing
conformance therefore does not close decision 2; it only makes the default path rarer.

## 7. Options and recommendations

### 7.1 Decision 1: what a non-OK create answer carries

**Recommendation M1: a create answer carries the minted ID only with status OK.** Every other status (validation,
type, overload, not-owner, fenced, a refused replay) carries the null ID. It closes H2-H4, H7 and H8 for IDs never
acknowledged, in both engines, with no format change, at the cost of one field. Rejected alternatives: waiting for
durability (U-7 style) changes nothing, because the lease is already durable (section 5); validating before minting
fails for remote creates, whose owner comes from the minted ID's hash (spec section 1; `rust/README.md` D-2).

PROPOSED wording (not applied): spec section 1, after "A failed create leaves a gap": "A create answer carries the new
ObjectID only when its status is OK; any other status carries the null ID." `docs/S1_ADMISSION.md` section 9: "the
answer carries the null ID" replaces "carries that ID ... clients must ignore". **AFR-G-01 is not changed.**

### 7.2 Decision 2: acknowledged IDs

The requirement (Codex, ID-A): an ID returned with OK never names another object, in every history the contract
supports, whether or not that history may lose data. Evidence that must survive for this: something that knows every
lease the old primary minted from. Local evidence (the superblock, the WAL) can be lost with the data it describes
(C7-C9, B3d). So the answer has to come from a place that does not lose it with the data.

| | Mechanism | Closes | Leaves | Cost / format | Verdict |
|---|---|---|---|---|---|
| **L1** | the authority as the only source: (a) every replicated group mints only from blocks given by its witness quorum's `leases` machine; (b) every start as primary and every promotion takes a fresh block before its first mint, and fails without one; (c) a replicated group with no authority is refused | H2-H8 for a replicated group, acknowledged or not (emulated: L3-L9, P2, E1), independent of any local evidence | standalone nodes (no authority; section 7.5); F9 and H11 | one Paxos round per primary start and per promotion; no format change; with the shipped engine the rule is a block size of exactly the shard count (section 7.4) | **recommended** |
| L1(b) rev 2 | rev 2's WAL check: take a fresh block when the WAL holds a lease at or above the recorded `next_lease` | B3, B3d under one lost or damaged superblock write | needs every lease's evidence on this node: false for C7-C9; a node that never minted in the lost block passes the check | a few lines in recovery | **withdrawn** (ID-B) |
| L2 | persistent reservation history: log or replicate each lease reservation (a WAL record before minting, or the lease in the replication hello) | H4 | H5 (an async or degraded standby never receives it), H6 (lost with the data); B3d unchanged | WAL or wire format change; every reservation would have to wait for the standby, which a degraded group lacks | no |
| L3 | fail-closed promotion: refuse to promote a standby that may lack an acknowledged create | H5, H6 only if the loss can be detected | a standby cannot know what it never received; the witness compares no LSNs (P5); D-02 has no watermark yet | needs D-02 and a protocol change | no: it trades availability for a check nobody can perform today |
| L4 | skip ahead at every promotion by a fixed margin (FoundationDB-style) | H4 when the old primary restarted fewer times than the margin | no bound exists on unreplicated restarts; H5, H6 aliasing stays possible | none | no: not provable |
| L5 | the four-slot node record (D-02 design direction) | H2, H3 for every metadata field | H4-H7 | format change, under HOLD | stays the R-23 answer for term and epoch; not needed by L1 |

See 7.4 for why L1 holds and what it costs.

Prior art for L1 [FACT-EXT]: ZooKeeper prefixes every transaction ID with the leader's epoch (`ZxidUtils.makeZxid`,
`epoch << 32 | counter`, `ZxidUtils.java:29-30`), and a new leader starts at an epoch above every epoch a quorum
accepted (`Leader.getEpochToPropose`, `Leader.java:1462-1495`; `zk.setZxid(makeZxid(epoch, 0))`, `:655-657`,
`apache/zookeeper` master as fetched 2026-12-11). A new leader's IDs therefore never collide with an old leader's, even when the
old leader's last proposals were lost. Kafka's producer ID blocks (7.3, item 3) are the same idea with blocks.

PROPOSED wording (not applied): AFR-G-02 gains: "In a replicated group, a node mints only from a block of leases that
the group's lease authority gave it since it last started as primary or was promoted; without one it does not start
as primary and is not promoted." AFR-G-01 keeps "never reused within a space, whether or not the object was deleted",
with no exception for loss.

### 7.3 Prior art (primary sources)

1. **PostgreSQL sequences** [FACT-EXT, `postgres/postgres` tag `REL_17_2`]. `nextval` WAL-logs 32 values ahead
   (`src/backend/commands/sequence.c:53-58`, `:700-727`) and the record is flushed only by a committing transaction
   ("acquire an xid, so this transaction's commit will trigger a WAL flush and wait for syncrep", `:798-800`). The
   documentation states the consequence plainly: if the cluster crashes before the transaction that called `nextval`
   commits, "it is uncertain whether the sequence will have its original or updated state after the cluster
   restarts ... if you wish to use a sequence value for persistent outside-the-database purposes, make sure that the
   `nextval` call has been committed" (`doc/src/sgml/func.sgml:19610-19619`). Values of aborted transactions are never
   reclaimed but are not promised unique either. **Take:** a value handed out by work that did not commit is not a
   durable identity; PostgreSQL documents the reuse, M1 removes the exposure (decision 1).
2. **FoundationDB recovery** [FACT-EXT, `apple/foundationdb` tag `7.3.43`, `fdbserver/ClusterRecovery.actor.cpp:1138-1158`].
   A new epoch starts at `lastEpochEnd + MAX_VERSIONS_IN_FLIGHT`: a skip-ahead that is sound because proxies can never
   run more than that far ahead of the durable log. **Take:** L4 works only with such a bound; SNC has one for a single
   superblock write but none for unreplicated primary restarts.
3. **Kafka producer IDs** [FACT-EXT, `apache/kafka` tag `3.7.0`,
   `server-common/.../ProducerIdsBlock.java`]: brokers claim IDs from blocks allocated through the controller.
   **Take:** the same design as SNC's lease blocks, which is why K2 and B4-B9 pass.
4. **etcd ID generator** [FACT-EXT, `etcd-io/etcd` tag `v3.5.17`, `pkg/idutil/id.go:32-56`]: member ID + a 5-byte
   millisecond timestamp + a counter; uniqueness across restarts rests on the clock not going back. **Take:** rejected
   for SNC (AFR-G-46: no safety property depends on clocks).
5. **MongoDB ObjectId** [FACT-EXT, `mongodb/mongo` tag `r7.0.14`, `src/mongo/bson/oid.h:77`, `:207-209`]: timestamp + a
   5-byte per-process random value + a counter. **Take:** probabilistic; SNC's format and C12 chose determinism
   (spec D4 rejected random IDs).

Nothing here was copied; the comparison only checks which class each mechanism belongs to.

### 7.4 Why L1 holds (answer to ID-B)

Definitions. A *mint epoch* begins when a node starts as primary or is promoted, and ends when the process stops,
crashes or is withdrawn. A *mint* is `Minter::next()`: ID = (lease, sequence).

Premises:
- **A1, disjoint blocks** [FACT-SRC]: the authority returns a block only after its Paxos proposal of `next N` is
  chosen, and each chosen value starts where the previous one ended (`snc_witness.cpp:252-273`; F8 approved,
  `docs/PAXOS_BALLOTS.md`). Two returns never overlap, to the same node or to different ones. This holds only while
  F9 stays excluded (no witness loses or rolls back its acceptor state).
- **A2, counter leases below blocks** [FACT-SRC, INF]: blocks start at 2^32 (`kFirstBlockLease`); a space minted from
  its own counter before blocks used fewer than 2^32 leases. This does not cover a node that runs **without** blocks
  after blocks were in use: a seeded standby's rebase and checkpoint raise `next_lease` to `max_seen + 1`
  (`engine.cpp:1223-1228`, `:1533`), inside the authority's range, so such a node started or promoted without
  `lease_blocks` would mint in others' blocks. Nothing refuses that today; I-3 must (review C). The in-memory mode
  ignores `lease_blocks` (`engine.cpp:682-690`); `snc_server` refuses `--control` without a data directory
  (`snc_server.cpp:684`), the Engine API does not.
- **A3, a standby mints nothing** [FACT-SRC]: the mint sites are `create` (`shard.cpp:360`, refused on a standby at
  `:358`), `record_session` (`:1218`, reached only from client writes, refused on a standby or withdrawn primary at
  `:542`, `:551-555`, and from `run_create`, whose requests come only from a guarded `create`), and
  `write_slot_state` (`:3608`, every caller guarded: `:3781`, `:3916`, `:3958`, `:3990`, `:4156`). One window rests
  on another mechanism: between `rt_->start` (`engine.cpp:1083`) and `set_replication` (`:1233`) a standby's shards
  are not yet flagged as standby, and nothing mints only because operations are refused until the engine is RUNNING
  (review C).
- **A4, one epoch mints distinct IDs** [FACT-SRC]: each shard mints from one lease with a 64-bit sequence that only
  grows in memory (`object_id.h:51-61`); the shards' leases are `base + shard` (`engine.cpp:68`, `:1422`); with
  blocks, the in-run rebase (`engine.cpp:1228`) never runs (`lease_hi != 0`).
- **Rule (b)**: before an epoch's first mint, all its shards' leases lie in a block the authority returned for that
  epoch.

Claim: two mints in groups that share one authority never produce the same ID, whatever happened to any node's
superblock, WAL, checkpoint or directory, and whatever a standby missed.

Proof [INF]: let two mints have IDs (l1, s1) and (l2, s2). In the same epoch, the same shard gives distinct sequence
numbers and different shards distinct leases (A4). In different epochs, l1 and l2 lie in blocks returned for
different epochs, which are disjoint (A1, rule (b)). Mints before blocks used leases below 2^32 (A2). A standby
contributes no mints (A3). No step reads local state, so no loss of local state can break it. ∎

Codex's five cases:

| Case | Why no reuse | Evidence |
|---|---|---|
| a live object created under a lease whose superblock reservation was lost | the restart is a new epoch: a fresh block | L3 distinct, no abort (B3 aborts today) |
| an acknowledged object later deleted | the same; deletion is irrelevant, nothing is read | L3d distinct (B3d reuses today) |
| an object whose earlier WAL records were reclaimed after a checkpoint | the proof reads no WAL or checkpoint | E1: every local trace removed (stronger than reclaim), distinct; E0 without the authority reuses. A real reclaim was not run |
| a node restarting after a failed or interrupted promotion | a promotion that gets no block changes nothing and the node stays a standby (A3); one that got a block and crashed starts a new epoch later, with another block | A2 refused; P2 distinct (P1, P0 too) |
| a node that cannot reach its authority | no block, no epoch: it does not start as primary and is not promoted. A running primary needs no authority | A1, A2 refused |

The emulation [FACT-SRC, INF]: the shipped engine takes a block at start only when it has none or has used it up
(`engine.cpp:1066-1069`). Every write that sets the lease fields leaves `next_lease` at the block's end
(`engine.cpp:1071-1073`, `:1398-1406`, `:1968`) or no block at all (`seed.cpp:269`). So with blocks of exactly the
shard count, every start as primary and every promotion takes a fresh block, whatever the shard count was before.
The L, P2, A and E runs are therefore rule (b) on the unchanged engine, with a stand-in authority. They are evidence
for the design, **not verification of an implementation**.

Attempts to break it:
- The rolled-back superblock names an older block that still has room: impossible under the emulated rule (every
  stored block is used up), and irrelevant under the real rule, which never reuses a stored block.
- A seeded standby's shards hold the primary's `next_lease` (`seed.cpp:131`, `:269`; `engine.cpp:68`), a lease that
  lies in someone's block. This is safe only because of A3, so A3 becomes obligation I-4.
- Two primaries at once: each has its own block, so IDs stay distinct. The divergent data is R2′'s concern.
- A block answer is lost and the node asks again: the first block is never used, which wastes space and nothing else.
- A witness loses or restores its acceptor state (F9), or the whole cluster, witnesses included, is restored from an
  older snapshot: blocks can repeat. **Residual**, excluded on the same terms as terms and placement.
- Objects migrate between groups and keep their IDs; the destination mints only from its own blocks (A1).
- The lease space runs out: the authority answers NO, so the node fails closed (`snc_witness.cpp:264`).
- An Engine configured with `cluster` but no `lease_blocks` (review A): rule (c) refuses it.

Unresolved: A3 is read, not tested; the emulation ran with one shard only; A2's bound (not checked on any deployed
space); the rule with real witnesses and `snc_server` (they ask for 2^16 leases, `tools/control.h:115`, so the
emulation could not use them); H8.

Implementation obligations (none authorized; C++ after B1 or with cody's yes):
- **I-1** B3 and B3d, unchanged, rerun against the implementation: distinct, no abort. **B3d stays UNRESOLVED until
  then.**
- **I-2** every start as primary and every promotion takes a fresh block. Either `snc_server` asks for blocks in
  every replicated mode (today only with `--control`, `tools/control.h:247`) and takes exactly what an epoch needs,
  or the engine always takes a block at start. Which one is the implementation's choice.
- **I-3** a replicated configuration with no lease authority is refused at start, as is any start or promotion
  without blocks of a directory that ever held one or was seeded (A2 gap).
- **I-4** a test that a standby mints nothing, on every path, including the window before replication is set (A3).
- **I-5** A1 and A2 stay fail-closed; C1-C9, the L, P and E cases, and the controls rerun against the
  implementation, once with real witnesses.

Cost [INF]: one Paxos round per start as primary and per promotion. A primary cannot restart while its witness quorum
is unreachable; today it can if its held block has room. That is the availability this rule spends. At 4 shards, the
lease space (2^56 - 2^32) lasts more than 2^50 starts.

### 7.5 Standalone nodes (no replica, no authority)

L1 does not apply to them. They rely on M1 and the recovery rebase over every WAL record: Rust takes the maximum over
all replayed records (`shard.rs:120-131`); C++ does the same without blocks, deletes included (K3d). Argument [INF],
under the fault model (one lost or damaged superblock write): the copies alternate, so the recovered copy is the
generation just before the newest write. Leases that only the newest write reserved were minted after it. No
checkpoint commit followed it, because such a commit is itself a later write, and the rollback would then land at or
after the reservation. So none of their records was reclaimed, and the rebase sees every ID minted under them that an
OK answer named. Evidence: K3, K3d, and Rust `tests/shard.rs:252`. Beyond the fault model (E0: the directory lost) a
standalone node reuses IDs, but it has then lost the whole space.

### 7.6 Implementation (C++, after B1)

On its own branch, held until B1 closes [FACT-SRC, FACT-RUN]:
- `Engine::start` takes a fresh block at every start as a primary; without `lease_blocks` it refuses a replicated
  node (primary or standby) and a directory that minted from blocks (`lease_hi != 0` or `next_lease >= 2^32`), and,
  after replay, one whose WAL or checkpoint holds an ID at or above 2^32. With blocks, an ID at or above the fresh
  block's start refuses the start (the authority rolled back, or another one).
- `Engine::promote` takes its block through the same check; an ID replicated into it refuses the promotion.
- A block below 2^32, or below the directory's `max(lease_hi, next_lease)`, is refused (another authority, or one
  that lost its state).
- `snc_server` takes blocks from `--control`, else the new `--leases HOST:PORT,...` (lone `snc_witness` processes
  serving only `LEASES TAKE`, for pairs with no witness gate; refused with `--control`), else `--witness`.
- A standby's start no longer advances `next_lease` (its restarts used to climb toward the next block and could make
  a promotion refuse a correct block), and its checkpoint raises `next_lease` above every ID it installed even
  when it once held a block, so a later promotion refuses a block below them.

Obligations:
- **I-1** `tests/test_lease_authority.cpp` i1 runs B3, B3d and C5 on the real engine with 2^16 blocks. Before the
  change B3 aborts ("ObjectID minted twice"), B3d and C5 mint an answered ID again; after it all are distinct.
  B3d+C (deleted, two checkpoints reclaimed the records, restarted) is distinct before and after. **B3d is
  closed for C++ by this test**, once merged.
- **I-2** i2: three starts, three blocks, each above the last; promotion: a fresh block.
- **I-3** i3: refused without an authority (replicated primary, standby), after blocks (superblock and WAL paths,
  a seeded `next_lease`).
- **I-4** promotion: a standby asks for nothing and its create is refused; a promotion without a block changes nothing
  (term 0 on disk). The window before `set_replication` is read, not tested.
- **I-5** authority: down, replaced, rolled back (with the superblock), a block inside the one held, a block below a
  seeded `next_lease`, garbled blocks (below 2^32, past 2^56): each refused. `promotion_in_block`: a block holding an
  ID the standby received is refused, and the standby's checkpoint raises `next_lease` above those IDs. Each check
  was removed in turn and its test failed (standby `next_lease` climb, in-block promotion, 2^32 floor, 2^56 ceiling,
  each half of `max(lease_hi, next_lease)`, the standby checkpoint raise).
  `tests/test_lease_witness.py`: three replicated `snc_witness`; three starts with fresh blocks, one with a witness
  down; a majority down refused; witnesses restarted on their state continue above; the promoted standby's block is
  above all; fresh witnesses (state lost) give a block below one used, refused.

Cost, now measured in the suites: a primary cannot restart while its authority is unreachable. Under `--control` the
authority is the control members, so a primary no longer starts from its stored map at all; only a standby does.
`test_migrate` *-restart, `test_fail_closed` F18 and legacy L8 now check that refusal and its reason, then the restart
once the control plane is back; `test_cluster` keeps the stored-map start covered at the engine level with a stand-in
authority.

Unresolved (from two independent reviews, none a reuse with a correct authority):
- Authority rollback (the same authority, an older state) is caught only when the directory holds evidence above the
  block it gets; F9 stays the guard. Replacement and independent authorities are closed by 7.7.
- Closed by L1-C (Codex review of #269): a node of a multi-group cluster (`--cluster` with two or more groups, on disk
  or in memory) is refused without the authority, and an in-memory node with one takes a block too; before, two groups
  minted from their own counters and could mint one ID twice once a slot moved. `test_lease_authority cluster` (refused
  both ways; with blocks, two groups' leases are disjoint; each check's removal fails it). A single-group cluster and a
  standalone node keep their own counter: no slot can move to another group.
- A standby's shards hold a lease from `next_lease`, which may lie in another node's block; nothing mints there
  (creates, sessions and slot state are refused on a standby), but that is read, not tested before `set_replication`.
- A promotion refused by the replicated-ID check has already stopped taking records (`stop_standby`); only an
  authority rollback reaches it.
- `test_sync_readiness` s10 (no promotion with a witness majority down) can no longer tell a witness-side regression
  from the missing lease block. `test_ready_order` mixed-version runs (only with `SNC_OLD_BUILD`) need witnesses
  that serve `LEASES TAKE`.
- Other: the `bench/` scripts that start replicated pairs without `--witness`/`--control` (`run_promotion.py`,
`run_seeding.py`, `run_standby_reads.py`, `run_replication.sh`, `conventional/run_replication.py`) and
`experiments/afr_r33_torn_group/standby_divergence.py` now start a lone `snc_witness` and pass `--leases`
(`snc_bench` gained `--leases` for `--replica-of`). Each was run briefly; recorded results were not rerun or changed,
and `standby_divergence.py` prints the recorded `standby_output.txt` again (IDs aside). Rust has no replication and
needs no change.

### 7.7 One named authority (L1-D)

Codex (re-review of #269, finding L1-D): every group must take blocks from one shared, verifiable authority. Before
this, nothing tied a node to *which* authority: two groups each on its own lone authority both got blocks from 2^32,
and once a slot moved between them, one ObjectID was minted twice [FACT-RUN: `test_lease_authority two_authorities`
before the change aborted with "ObjectID minted twice"; with `snc_server`, two lone authorities both gave lease
`0x100000000`, no ID was minted twice only because static nodes cannot move slots, `tools/snc_server.cpp:1375`].
cody approved the identity design and its format changes ("Yes to identity.", `docs/handoff/PR269_L1D_Owner_Decision.md`).

Prior art [FACT-EXT]: etcd refuses a member whose cluster ID differs ("request cluster ID mismatch", etcd FAQ);
CockroachDB refuses a node whose stored cluster ID differs from the cluster it joins (cluster setup troubleshooting);
Kafka stores `cluster.id` in `meta.properties` and refuses a broker whose ID differs (KIP-1262). Each is an ID
created once and checked at join; none of them detects a rollback of the thing it names.

Design [FACT-SRC]:
- The `leases` machine's body is `next N id X`. The ID is a random odd 64-bit value chosen at the first round
  that finds none (a fresh authority, or legacy state from before identities), and every later round keeps it.
  `LEASES TAKE n` answers `BLOCK lo hi X`; `LEASES ID` answers `ID X` (one Paxos round, like a take of 0).
  `snc_ctl --control ... lease-authority` prints it.
- The superblock gains `lease_authority` (u64, 80 to 88 bytes, inside the CRC'd 4 KiB block, format version
  unchanged): the authority this directory took blocks from, written with the block.
- `Engine::Config::lease_authority` names the cluster's one authority (`snc_server --lease-authority HEX`).
  A multi-group cluster is refused without it.
- Every block is checked, at every start as primary and every promotion (both go through `take_lease_block`; no
  other path mints from a block): the reply carries an ID, it is the one the configuration names (when it names
  one), it is the one the directory recorded (when it recorded one), and the block is not below what the directory
  used. Any mismatch refuses the start or the promotion before the superblock changes (term and lease fields
  unchanged; a refused first start of a fresh directory can leave its role file and empty directories).
- One authority across groups: under `--control` (the only mode where slots move) every group takes blocks from
  the control quorum, so a node naming any other ID is refused. Static `--cluster` nodes name it by configuration
  only; nothing compares two static groups' IDs, and their slots cannot move.

Migration rule (fail-closed):
- A directory from before identities (`lease_authority` reads 0; it may hold blocks) adopted the ID of the first
  authority whose block passed the existing below-used check. Since N2 (`docs/AFR_SPACE_LINEAGE.md` section 4,
  cluster admission slice 4) one that held a block never adopts: it is refused and must be reseeded from a verified
  peer.
- Legacy witness state (`next N` with no ID) gets an ID at its next round: the same lineage, now named.
- An old witness answers `BLOCK lo hi` without an ID: a new node retries until its wait runs out, then refuses
  ("no mint lease block").
- An old witness binary in a set that already has an ID writes its next value without it; the next new round then
  mints another ID, and every node bound to the first is refused from then on, with no in-place recovery
  [FACT-RUN, review A2]. Rule: upgrade every witness before any node runs the new binary, and never run an old one
  after.
- A seed (reseed, `--rejoin`) does not carry the ID: a seeded standby's directory reads as pre-identity until its
  first block. Every replicated node is bound by its configured ID (7.8).
- An old binary reading a new directory ignores the field; written back by it, the field reads 0 and the next
  new binary adopts again under the below-used check.
- Replacing the authority on purpose is not supported in place: a new authority means new data directories (or a
  reseed), and a new `--lease-authority` in every node's configuration.

**A matching ID does not protect against rollback.** The ID names the authority, not the state of its counter: a
witness quorum restored from an older copy keeps its ID and gives blocks again. Only the below-used check catches
that, and only when this directory holds evidence above the block. The witness-state durability rules
(`docs/PAXOS_BALLOTS.md` 6 and 9, `--new-state` once, F9) stay mandatory.

Tests [FACT-RUN], each check removed in turn and its test failing (start check without a named authority; recording
the ID at start; recording it at promotion; configured-ID check; directory-ID check; zero-ID check):
- `test_lease_authority identity`: the ID recorded and a restart with it; another authority above, a replaced one
  from 2^32, one without ID, each refused; the same ID rolled back refused only by the below-used check; a configured
  ID that differs; a pre-identity directory refuses a fresh authority (below-used) and adopts one above, then refuses
  the old one; promotion with a directory or configured ID that differs is refused with term 0, and with the right
  one records it.
- `test_lease_authority two_authorities` (the L1-D reproduction, now a default regression): group B on its own
  authority is refused; on the shared one, a slot moved from A to B gets IDs not among A's.
- `test_lease_authority cluster`: no named authority, or another authority, refused on disk and in memory.
- `tests/test_lease_witness.py`: the ID survives witness restarts; witness state rolled back to an older copy keeps
  the ID and is refused by the below-used check; fresh witnesses get another ID and are refused for it; two lone
  authorities with a two-group static cluster: the node on the other one, or naming none, is refused.

Unresolved / open:
- Rollback of the named authority with no evidence above the block in the directory (as before; F9 is the guard).
- `bench/lab/lab.py`: fixed in 7.8.
- `experiments/afr_lease_reuse/repro.cpp` (recorded evidence, not built by CMake) uses the old 3-argument
  `lease_blocks` and no longer compiles against this engine; it is left as recorded.
- `test_s1` failed once in a full `-j4` run on a port collision (`bind ... Address already in use`) and passed when
  rerun; it leaves its processes behind when it fails that way (pre-existing).
- ~~A replicated pair may omit `--lease-authority`~~: wrong, see 7.8 (L1-E). A standalone node and an unreplicated
  single-group member still may; nothing else mints for their slots.

### 7.8 Both members of a pair name the authority (L1-E)

Codex (re-review of #269 at 68b9ec2, finding L1-E, a code-level hypothesis): a single replicated pair was not
required to name its authority, and a seed does not carry it, so a standby whose configuration and directory name
none is promoted by whichever authority answers. If that is another authority whose counter overlaps the
primary's, the standby mints IDs the primary acknowledged and never replicated.

Reproduction [FACT-RUN, 68b9ec2 plus the test only]:
- Real processes (two lone `snc_witness` authorities): an async primary on A acknowledged 16 creates with its
  standby down; the standby, started on B and promoted, minted 16 IDs, all 16 among the acknowledged ones. With the
  standby on A: 0.
- Engine (`test_lease_authority pair`, forked primary, async replica to a port nobody serves): 8 of 8 reissued.
  Not run: Codex's exact variant (a seeded standby missing only the last writes); its cause is the same.

Fix [FACT-SRC]:
- Every replicated node (`--replica-of`, or `--standby`), and a seed source that mints from blocks (`--seed-port`),
  is refused at start without a named authority, as a multi-group member already was. The configured ID is then
  checked against every block, at start as primary and at promotion (7.7).
- A standby records the ID it names in its superblock at every start, and refuses to start naming another (replaced
  in 7.9 by the verified record). So its
  directory, restarted as a primary (without `--standby`, which `snc_server` documents as a way to promote), named
  or not, takes no block from any other authority.
- A directory last a standby's that recorded none (from before this change) does not start as a primary without a
  named authority.
- No wire or on-disk format change (the superblock field is 7.7's).

Tests [FACT-RUN]: `test_lease_authority pair`:
- a standby naming none is refused at start;
- named A while B answers, its promotion is refused with term 0;
- its directory (recording A) restarted as a primary unnamed, as a primary naming B, or as a standby naming B:
  refused;
- a pre-identity standby directory started as a primary unnamed: refused;
- a seed source naming none: refused;
- on A, no acknowledged ID is issued again.

Each check removed in turn fails it: the replicated-node start check (the standby starts and 8 of 8 are reissued),
the standby's record, its mismatch check, the former-standby check, the seed-source check. `test_lease_witness`
repeats the pair with real processes (refused at start; promotion refused with role still `s`; the directory
restarted as a primary on B refused; on A, none reissued). The reproduction script now stops at the standby's start
("a replicated node mints only from lease blocks of its named lease authority").

Review (three reviewers, told to break it), first round on the start check alone: a standby restarted as a plain
primary on another authority reissued 16 of 16 [FACT-RUN]; fixed by the record above. Also confirmed: refused
starts leave the directory byte-identical (SHA-256), apart from the other authority's counter moving on.

Residual [FACT-RUN] (closed by 7.9): the members are configured, not compared. A primary naming A and a standby that names B from
its first start (and takes blocks from B) is a configuration error that still reissues (8 of 8 in `pair`, printed,
not asserted; 16 of 16 with real processes, sync or async). Closing it needs the members to compare IDs: the ID
carried by the seed or the replication handshake and checked by the standby (Codex's other option), a wire change,
not built, for cody to decide. AFR-G-01 is unchanged; the rollback protections are unchanged. Old binaries do not
know the flag and enforce nothing (mixed-version pairs stay exposed). In-memory nodes cannot replicate or be
promoted, so they are not checked. A directory written before 7.7 (a former primary's, `lease_authority` 0) restarted
as a standby records the ID it names without proof; its promotion still meets the below-used and replicated-ID
checks. A copied authority state file (same ID, overlapping counter) stays undetected (F9, 7.7).

Cost: every test, bench script and experiment that starts a replicated node passes `--lease-authority` (read with
`snc_ctl --control ... lease-authority`); where a standby used to start before its witness, the witness now starts
first (it learns the space only from a serving primary, so it promotes nothing earlier). `bench/lab/lab.py` reads the
ID after `snc_ctl init` and passes it to every node (`test_lab_witness_guard` failed without it); its P2 diagnostic
pair has no lease source at all (since L1) and stays open.

### 7.9 The members verify the authority on the wire (L1-E closed)

Owner direction (cody, 2026-12-13, `docs/handoff/PR269_L1E_Owner_Decision.md`): carry the authority ID in the
replication handshake and the seed, verify it on both sides, fail closed, and promote only a standby with durable
evidence that it met a primary of the same authority. Built on #269 with #266 merged in [FACT-SRC]:

- **Wire, versioned.** `SNCREPL3`: `Hello` and `HelloAck` each end with `u64 lease_authority`; HelloAck status 5 =
  another authority. `SNCSEED3`: `SeedRequest` and `SeedHeader` each end with `u64 lease_authority`; seed status 4 =
  another authority. No `2` structure was extended in place. A peer of another magic is refused (`SNCREPL1`/`2` and
  `SNCSEED1`/`2` against `3`, both directions).
- **Checks.** The standby refuses a `Hello` whose ID is 0 or not its own and writes nothing; it records the ID only
  once its own checks (space, term, authority, history) accept the `Hello`. A sync primary whose standby is refused
  ships nothing and counts no ack; it degrades after `replica_timeout` as with a standby that is down
  (docs/SYNC_READINESS.md), and the refusal shows in both logs. The primary refuses a `HelloAck` whose ID is 0 or not its own and ships no record. The seed source refuses a
  request whose ID is 0 or not its own (status 4, no file sent); the standby refuses a header whose ID is 0 or not its
  own, before writing a file.
- **Durable evidence.** `DIR/lease_authority` (magic `SNCAUTH1`, the ID, crc32c; 20 bytes; tmp, fsync, rename, fsync
  of the directory) is written by a standby when it first accepts a primary's `Hello`, before it answers, and by a seed
  before the seeded superblock (which also carries the ID). A damaged file refuses the start (reseed). At every start
  the file's ID must equal the superblock's (when set) and, for a standby, the configured one. A file found in a
  directory without a superblock is removed (not this space's evidence).
- **Seeds.** A seed source answers (else status 3, retry) only if its own authority is verified, or it is a primary
  whose superblock names the authority it takes blocks from: a standby without the record does not pass on an
  authority nobody verified.
- **Promotion.** Refused, before any block is taken or the term moves, unless the standby verified its authority (the
  file existed at start, or a handshake since wrote it): a standby that never connected or seeded is not promoted, on
  any authority. A directory last a standby's without the file does not start as a primary either (the other way
  `snc_server` promotes); one whose role file is damaged or lost (it may hold a standby's records) needs the file too:
  blocks of its own do not show it stayed a primary (L1-F below). A legacy directory (from before role files) adopted with
  `--adopt-role primary` is the operator's statement, checked against the group as before (docs/LEGACY_ROLE.md). A promoted standby keeps the file; checkpoints do not touch it.
- **Migration.** A standby upgraded from an older version has no file: it must handshake with an upgraded primary (or
  be reseeded) before it can be promoted. Old and new nodes refuse each other, so a pair upgrades both nodes before it
  replicates again. Witnesses upgrade before nodes (7.7).

Tests [FACT-RUN]:
- `test_lease_authority pair`, primaries in child processes over real sockets, two authorities handing out the same
  blocks: the 7.8 reproduction (primary on A acks 8, standby down); a standby naming none refused at start; naming B, or
  A, but never connected: promotion refused (term 0) and its directory refused as a primary; connected to the primary on
  A while naming B: handshake refused, no file, promotion refused; naming A and verified, then down while the primary
  acks 8 more, restarted and promoted on A: 0 of 8 reissued, and the directory refuses a later start naming B; seeding
  naming B refused by the source (start refused, no file), seeding naming A records A; a raw seed request naming B gets
  status 4 and no file; a fake seed source naming B, or answering `SNCSEED2`, is refused by the standby; a `SNCREPL2`
  `Hello` is refused and verifies nothing; a fake standby answering with B's ID gets no record.
- Rollback (`identity`, unchanged): the same ID rolled back below what a directory used is refused by evidence; the ID
  cannot tell, as before.
- `test_lease_witness` repeats the pair with real `snc_server` and two lone `snc_witness` authorities.
- `test_afr_r33.py` T12 with old builds: `origin/main` (`SNCREPL1`) and #266 (`SNCREPL2`) against this build refuse to
  replicate or seed both ways; an upgraded #266 standby (history, no authority file) refuses promotion until its
  upgraded primary meets it, then promotes with the primary's balances.
- Negative mutations, each removed alone, each fails `test_lease_authority`: the promotion gate (8 of 8 reissued), the
  former-standby start check, the standby's handshake check, the primary's `HelloAck` check, the seed source's status 4,
  the seeded standby's header check, reading the file at restart, the seed writing the file, the standby's
  directory/configuration mismatch check; after review: the start gate for damaged or lost role files, removing a stray
  record in a new directory, the seed source's own verification, reading the seed magic first, the damaged-record
  check.

Review (three reviewers told to break it), round 1 [FACT-RUN, each 8 of 8 reissued, each fixed with a test and a
mutation]: a never-verified standby directory with its role file damaged or deleted started as a primary; a stray
file in a new directory counted as evidence; a standby without the record (an upgraded #266 standby) seeded a new
standby that then had the record for the authority it was configured with, and was promoted on it. Also fixed: the
record was written on a handshake later refused for its history; a `SNCSEED2` request held the seed thread until its
60 s timeout.

Round 2 [FACT-RUN]: no reissue found (full failover cycle on A, both directions, restarts); a legacy primary's
directory adopted with `--adopt-role primary` was refused (no identity before 7.7): fixed, tested. Tests added for a
damaged record, a record disagreeing with the superblock, an old seed request held open while the next is answered;
wire sizes are `static_assert`ed (64, 32, 32, 80 bytes). Removing the record/superblock agreement check fails no test:
the standby's mismatch check and `take_lease_block` refuse the same starts (kept as the earlier, clearer refusal).

Codex focused review of 030287e1, finding L1-F [FACT-RUN at 030287e1]: the round-1 gate let a directory whose role
file was missing or damaged start as a primary when its superblock named the configured authority ("blocks of its
own"). A directory that took blocks from B, then was a standby of the primary on A while naming B (handshake refused,
no record), its role file then removed or damaged, started as a primary on B with B handing out the primary's
block: 8 of 8 new IDs were IDs the primary on A had acknowledged, in both cases. Fixed by dropping that shortcut: a
missing or damaged role stays ambiguous and needs the verified record. `test_lease_authority pair` (L1-F, role gone
and damaged) refuses both; restoring the old condition reissues 8 of 8 again. `test_fail_closed legacy_primary` now
expects a tracked primary whose role file was lost to be refused.

Unchanged and still open:
- A role-tracked directory from before 7.7 (superblock authority 0) that lost its role file does not start as a
  primary: fails closed (reseed, or a handshake as a standby first).
- A directory last a standby's (role `standby`) must handshake or be reseeded before it starts as a primary, even a
  former primary that was a standby only briefly with no primary to meet: fails closed, costs a reseed.
- A primary's own directory whose role file is lost or damaged does not start as a primary (it never verified an
  authority with a primary): fails closed, costs a reseed. With lease blocks configured this replaces the start
  barrier it used to run. `--adopt-role` does not apply (the directory is role-tracked), so a lone surviving primary
  has no supported way back: restoring its role file by hand is the operator's statement, unchecked.
- `--adopt-role primary` on a legacy directory (from before role files) is not asked for the record; role tracking
  predates lease blocks, so such a directory holds no block IDs, and `adopt_primary_check` still applies.
- A matching ID says nothing about the counter: a rolled-back or copied authority state with the same ID is caught only
  by the below-used and replicated-ID checks (F9, witness-state durability and monotonic allocation stay mandatory).
- A directory written before 7.7 (a former primary's, `lease_authority` 0) restarted as a standby takes the configured
  ID; it still needs a handshake or seed before promotion.
- Two members configured with the same wrong ID (both B while the primary's blocks came from A) is 7.7's check: the
  primary itself is refused its block.

## 8. What was run and what was read

- Revision 1: two independent falsification reviews (Opus subagents, briefed to break the claims): review A found C8,
  C9, the refused-replay path and the H9 wording; review B reran the reproducers (3 of 3) and found the C1 byte
  overlap and the wrong first-start reason. All fixed.
- Revision 2 (Codex's ID-A): added K3d, B3, B3d, B4, B7, B8, B9; ran `tests/test_control.py` on this tree; read the
  m = 2, G-31 and G-35 records for section 6; ZooKeeper sources for 7.2.
- Ran: the Rust tests (3 tests; the 2 ignored ones fail as expected; `cargo fmt --check` and `cargo clippy
  --all-targets --release -D warnings` clean); the C++ repro, three full runs; `test_control.py` once. All
  `/tmp/snc-*` directories removed after the runs.
- Revision 3 (Codex's ID-B): added P0-P2, A1, A2, E0, E1 and the L cases (section 7.4), three full runs; withdrew
  rev 2's L1(b). Review C (an independent Opus subagent, briefed to break 7.4 and 7.5) found no break; it reran the
  repro once (identical) and found the A2 gap, the A3 start window and stale line numbers, all folded into 7.4.
- Not run: H8; an actual checkpoint reclaim (dominated by E1); any implementation of L1 (I-1 to I-5); C3-C9 in a real
  witness-pair configuration with blocks (`snc_server` does not ask for blocks without `--control`, so that
  configuration does not exist yet); a slot move in an Engine
  configured with `cluster` but no `lease_blocks` (review A: nothing refuses it, but the shipped server sets blocks
  whenever slots can move, `tools/control.h:247`; UNRESOLVED); any R640 work.
