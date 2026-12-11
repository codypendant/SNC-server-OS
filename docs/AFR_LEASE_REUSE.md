# ObjectID reuse after refused creates (U-5 residual, AFR-R-34)

Status: **PROPOSED**, revision 2 (after Codex's review of PR #260: HOLD, finding ID-A). Two separate decisions, one
recommendation each. No engine, format or contract change is made here; the reproducers are test and experiment files
only. C++ is pinned for B1 and untouched.

Revision 2 withdraws revision 1's proposal to record C7-C9 with the existing data-loss histories. An acknowledged ID
that later names a different object is identity aliasing, not loss, and the original non-reuse guarantee stays as it
is (Codex, ID-A).

Scope: item 4 of cody's 2026-12-11 review (the residual ObjectID lease problem left open by PR #257). AFR-R-33 and
U-7 are other threads; U-7 appears only where it touches this item (section 5).

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-RUN (ran it here), FACT-SRC (read in this repository's source),
FACT-EXT (read in another project's primary source), INF (inferred), HYP (untested guess).

## 0. Disposition (Codex format)

Two decisions, kept apart as Codex asked.

| Field | Decision 1: what a non-OK create answer carries | Decision 2: uniqueness of acknowledged IDs across failover and metadata rollback |
|---|---|---|
| Severity | MEDIUM for conforming clients (`docs/S1_ADMISSION.md` already tells them to ignore a non-OK answer's ID); HIGH as a class, because C3 and C4 need no fault | **HIGH**: an ID returned with OK later names a different object (C7-C9, B3d). Identity aliasing, distinct from loss |
| Verified (ran) | Rust C1, C2; C++ C1-C6, each 3 of 3 runs; controls K1, K3 distinct | C++ C7-C9 reissue OK IDs without lease blocks; with lease blocks B4, B7, B8, B9 are distinct; **new:** inside a lease block a lost superblock write makes the restart abort on "minted twice" (B3) or silently re-mint the ID of a deleted acknowledged object (B3d), while the same history without blocks is safe (K3, K3d). Real witness quorum: `tests/test_control.py` passes on this tree (the promoted member gets a fresh, disjoint block). Each 3 of 3 runs |
| Verified (read) | every path that returns a minted ID on a non-OK answer (section 3) | the rebase is skipped inside a block (`engine.cpp:1223`); every promotion takes a fresh block when blocks are configured (`engine.cpp:1370-1406`); `snc_witness` always runs the `leases` machine (`snc_witness.cpp:244-273`), but `snc_server` asks for blocks only with `--control` (`tools/control.h:247`); `--witness` gates the degrade (`snc_server.cpp:630`) |
| Inference, not run | H8 (in-doubt `E_FENCED`, same mechanism as C3) | the B cases used a stand-in for the `leases` machine; the real quorum was run only through `test_control.py` |
| Recommendation | **M1**: a create answer carries a non-null ObjectID only with status OK | **L1, a lease authority independent of the data** (section 7): (a) every replicated group mints only from lease blocks taken from its witness quorum's `leases` machine, and a promotion without a fresh block is refused (already so with `--control`); (b) when recovery finds in the WAL a lease at or above the superblock's `next_lease`, it takes a fresh block; (c) a replicated group with no lease authority refuses promotion |
| Owner / lane | cody (contract direction), Codex review; Rust change in the Rust lane; C++ after B1 closes or by explicit authorization | same |
| Verification | the ignored Rust tests (expected-failure evidence today) rewritten to the M1 rule; C++ C1-C6 show null IDs on refusals; K1-K3 stay distinct; differential test updated | C7-C9 and C3/C4 rerun in a witness-pair configuration with blocks: distinct; B3/B3d: distinct, no abort; a promotion with the quorum unreachable is refused; preserved C1-C9 and controls |
| Dependencies | none; independent of U-7 (section 5) | none on D-02 or D-06; R-23 (term and epoch rollback) stays open. Interacts with m = 2 and G-31 conformance (section 6) |
| Cost | one field set to null | one Paxos round per promotion (already paid with `--control`) and one per node start whose block is absent or used up (a 2^16 block lasts 2^16 / shards starts); a group cannot promote while its witness quorum is unreachable (it cannot promote safely today either) |
| Decision for cody | adopt M1 (yes/no) | adopt L1 as the direction for acknowledged-ID uniqueness (yes/no); keep AFR-G-01 unweakened |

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
| **L1** | lease authority: (a) every replicated group mints only from blocks taken from its witness quorum's `leases` machine; every promotion takes a fresh block first, and is refused without one; (b) when recovery finds in the WAL a lease at or above the superblock's `next_lease` (the superblock rolled back), it takes a fresh block before minting; (c) a replicated group with no witnesses refuses promotion | H4-H7 for OK IDs (B4, B7-B9; K2), H2/H3 inside blocks (B3, B3d: by (b), INF until run) | H11 (file-set restore older than the block; outside the model) | one Paxos round per promotion and per exhausted block; no format change (`lease_lo`, `lease_hi` and `LEASES TAKE` exist); (b) is a few lines in recovery | **recommended** |
| L2 | persistent reservation history: log or replicate each lease reservation (a WAL record before minting, or the lease in the replication hello) | H4 | H5 (an async or degraded standby never receives it), H6 (lost with the data); B3d unchanged | WAL or wire format change; every reservation would have to wait for the standby, which a degraded group lacks | no |
| L3 | fail-closed promotion: refuse to promote a standby that may lack an acknowledged create | H5, H6 only if the loss can be detected | a standby cannot know what it never received; the witness compares no LSNs (P5); D-02 has no watermark yet | needs D-02 and a protocol change | no: it trades availability for a check nobody can perform today |
| L4 | skip ahead at every promotion by a fixed margin (FoundationDB-style) | H4 when the old primary restarted fewer times than the margin | no bound exists on unreplicated restarts; H5, H6 aliasing stays possible | none | no: not provable |
| L5 | the four-slot node record (D-02 design direction) | H2, H3 for every metadata field | H4-H7 | format change, under HOLD | stays the R-23 answer for term and epoch; complements L1(b), not needed by it |

Why L1 holds [INF; premises FACT-SRC or FACT-RUN as cited]:
1. Blocks from the quorum are disjoint from every block anyone was ever given (Paxos on `next N`, tagged proposals,
   `snc_witness.cpp:252-273`; `test_control.py`).
2. A promotion mints only from a block taken after the old primary's last block (`engine.cpp:1370-1406`, base =
   `block_lo`), so nothing the old primary minted, acknowledged or not, received or not, can be minted again by the
   new one. This does not depend on what the standby holds, so it covers async, m = 1, degraded and outside-the-set
   promotions and a media fault on the survivor alike (B4, B7, B8, B9).
3. A node's own restarts stay inside its block; with (b), a rolled-back superblock cannot lead to minting under any
   lease still in the WAL, whether in the same block (B3, B3d) or in a newer block whose take was lost. What a lost
   superblock write can still rewind is a lease with no WAL record: M1 returned none of its IDs, and no OK answer
   named one (an OK create is in the local WAL first, `shard.cpp:784`; a lost WAL tail is D-02's problem, H10).
4. UNRESOLVED, read only: a promotion's superblock write lost before the new primary minted anything. The role file
   already says primary (`engine.cpp:1339` runs before the commit at `:1406`), so the node restarts as a primary with
   the standby's old lease fields. If those name no block, startup takes a fresh one (`engine.cpp:1066-1069`); what a
   seeded standby's lease fields hold was not checked.

What L1 does not cover: a restored file set or VM snapshot older than the current block, together with the witness
quorum's own state (F9, a witness that loses its acceptor state, is excluded the same way, `docs/PAXOS_BALLOTS.md` section 6); H11 generally.

Cost [INF]: one Paxos round on the witness quorum per promotion (already paid in `--control` mode) and per node start
whose block is absent or used up. A block is 2^16 leases and a start uses one per shard, so with 4 shards a node takes
a new block about every 16,000 restarts. A group whose quorum is unreachable cannot promote; it cannot promote safely
today either (R2′). Standalone nodes (no replica) need no authority: for them only H2 and H3 apply, which the WAL
rebase and M1 already cover.

Prior art for L1 [FACT-EXT]: ZooKeeper prefixes every transaction ID with the leader's epoch (`ZxidUtils.makeZxid`,
`epoch << 32 | counter`, `ZxidUtils.java:29-30`), and a new leader starts at an epoch above every epoch a quorum
accepted (`Leader.getEpochToPropose`, `Leader.java:1462-1495`; `zk.setZxid(makeZxid(epoch, 0))`, `:655-657`,
`apache/zookeeper` master as fetched 2026-12-11). A new leader's IDs therefore never collide with an old leader's, even when the
old leader's last proposals were lost. Kafka's producer ID blocks (7.3, item 3) are the same idea with blocks.

PROPOSED wording (not applied): AFR-G-02 gains: "In a replicated group, every lease is taken from the group's lease
authority (its witness quorum) before it is used; a promotion takes a fresh one first, or does not happen. Recovery
that finds a lease at or above the recorded next lease takes a fresh block before minting." AFR-G-01 keeps "never reused within a
space, whether or not the object was deleted", with no exception for loss.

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

## 8. What was run and what was read

- Revision 1: two independent falsification reviews (Opus subagents, briefed to break the claims): review A found C8,
  C9, the refused-replay path and the H9 wording; review B reran the reproducers (3 of 3) and found the C1 byte
  overlap and the wrong first-start reason. All fixed.
- Revision 2 (Codex's ID-A): added K3d, B3, B3d, B4, B7, B8, B9; ran `tests/test_control.py` on this tree; read the
  m = 2, G-31 and G-35 records for section 6; ZooKeeper sources for 7.2.
- Ran: the Rust tests (3 tests; the 2 ignored ones fail as expected; `cargo fmt --check` and `cargo clippy
  --all-targets --release -D warnings` clean); the C++ repro, three full runs; `test_control.py` once. All
  `/tmp/snc-*` directories removed after the runs.
- Not run: H8; L1 point 4; L1(b) (it is a proposed change); C3-C9 in a real witness-pair configuration with blocks (`snc_server`
  does not ask for blocks without `--control`, so that configuration does not exist yet); a slot move in an Engine
  configured with `cluster` but no `lease_blocks` (review A: nothing refuses it, but the shipped server sets blocks
  whenever slots can move, `tools/control.h:247`; UNRESOLVED); any R640 work.
