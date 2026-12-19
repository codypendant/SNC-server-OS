# F. Systems built on the same core idea as SNC: engineering lessons for SNC's open core problems

Worker F, 2026-12-19. SNC repo read at commit `c3fd023` (read-only clone).

## How to read this file

- **What SNC already has, so it is not repeated here.** `docs/STATE_NATIVE_COMPUTING_LINEAGE.md` already
  places Grasshopper, EROS/CapROS/KeyKOS, IBM i, Aurora, Twizzler, DBOS, Temporal, Restate, Orleans,
  Durable Objects, Cloudburst and Netherite in a conceptual lineage. It contains no mechanism-level detail on
  any of them. `docs/research/README.md` lists the Styx, Restate, Orleans, SpacetimeDB and DBOS reviews as
  "not started". A grep of `docs/`, `README.md` and `AGENTS.md` found no mention of Valkey, Squall, Megaphone,
  CPR, ScyllaDB tablets, output gates, Bifrost, or continuous checkpointing. So every lead below is new to
  the repo at the mechanism level.
- **Limit of my SNC reading.** I read the SNC docs named in the brief (some only by section), not the code.
  Statements about what SNC "does" are taken from those docs.
- **Read level.** READ = I fetched the page/paper and read the relevant part. PARTIAL = only part was
  reachable. SNIPPET-ONLY = search result only.
- **Caveat on every READ.** My fetch tool returns an extraction of the page made by a small model, not the
  raw bytes. Quoted sentences below are as that tool returned them; I did not byte-compare them against the
  originals. Anyone relying on an exact quote or number should re-open the URL. Where the tool said a page
  did *not* cover something, I say so rather than fill the gap.
- **Labels on the application to SNC.** CONFIRMED = the source itself states the technique solves that
  class of problem (in its own system). HYPOTHESIS = my inference that it transfers to SNC. UNRESOLVED = open.
  No lead here is "CONFIRMED for SNC": nothing was tested on SNC.
- No page tried to direct me (no injected instructions seen).
- No code was copied. Licences are given where I looked at a code host.

---

## Lead 1. Styx online migration (the review SNC ordered before S2/S3)

**SNC problem.** `MIGRATION_STAGING.md` S2 (converging copy-ahead) and S3 (streamed transfer); research
README 1.1 asks how Styx handles background vs on-demand movement, routing while state is in flight, and
guarantees across cut-over; README 1.5 asks that the "2026 VLDB Journal Styx paper" citation be verified.

**What the source says.**
- The citation exists: "State Migration in Styx: Towards Serverless Transactional Functions", Psarakis,
  Christodoulou, Siachamis, Fragkoulis, Katsifodimos, VLDB Journal vol. 35, issue 4, article 31 (2026),
  DOI 10.1007/s00778-026-00971-x (TU Delft repository record).
- Two methods: a Stop-and-Restart baseline (each worker rehashes its partitions, writes new partitions to
  storage, restarts) and Online Migration (OM).
- OM: each worker rehashes its keys and builds a **routing table instead of moving data**; the coordinator
  builds the new dataflow graph. Data then moves two ways: **on demand** (keys an epoch's transactions touch
  are moved synchronously) and **asynchronously** in batches during idle time, "not constrained by the
  epoch-ending barrier".
- Routing: old partitions stay as "shadow partitions" that only forward. A transaction needing a key that
  has not arrived blocks until it arrives; the paper argues this is safe because each worker is a single
  coroutine process.
- Failure: "snapshots are switched off mid-migration"; on a failure "Styx will recover from the latest
  snapshot and restart the migration without compromising correctness". The paper itself notes the cost:
  fault tolerance is off during migration, so the rollback window grows.
- Numbers (10 GB, 16 to 12 workers): S&R downtime about 14 s (YCSB) and 43 s (TPC-C); OM about 5 s and 10 s.
- Trigger policy and autoscaling are "left for future work"; no replication/HA yet.

**URLs.** https://repository.tudelft.nl/file/File_36a68521-1ea1-46b3-9746-7ab51bf0320c (paper PDF);
https://repository.tudelft.nl/record/uuid:0e8cf53a-df23-4c7b-8dfe-8d63a01be8f3 (record);
https://github.com/delftdata/styx (code; licence Apache-2.0 per the repo page; its README describes the
SIGMOD '25 paper, not the migration paper).

**How it could apply.**
- Styx's design is the *opposite ordering* to SNC's: Styx switches ownership first and pulls state after
  (destination-first, pull-on-demand); SNC copies first and switches ownership last by placement CAS. Styx
  buys a short unavailable window at the price of (a) state split across two owners mid-move and (b) no
  checkpoints during the move, with "restart the migration from the last snapshot" as the failure answer.
  SNC's fail-closed model (MS-1..MS-4, serving proof) cannot adopt (a) without giving up "one authoritative
  owner per object at an instant" as a simple per-slot fact. HYPOTHESIS: Styx is evidence *for* SNC's
  copy-ahead-then-seal order, not a design to import; the review can say so with this citation.
- The fail-closed question README 1.1 asks ("how Styx decides who may serve state after a failure during
  migration") has a plain answer from the paper: it does not decide; it rolls the whole system back to the
  pre-migration snapshot. That works only because Styx's input is a replayable log (Kafka) and it has no
  replication. SNC has acknowledged client writes and cannot roll back. CONFIRMED (for Styx) / the
  non-transfer is my inference (HYPOTHESIS).

**Read level.** READ for characters 0 to 100,000 of the paper; the final ~13,000 characters (likely
references/appendix) not read.

---

## Lead 2. Valkey 9.0 and Redis 8.4 "atomic slot migration": the industry abandoned key-by-key moves for SNC's shape

**SNC problem.** `MIGRATION.md` (seal, staged copy, commit by placement CAS, E_MIGRATING window) and S2/S3;
invariant 18 (duplicate resolved before a refusal that invites a resend).

**What the sources say.**
- Legacy Redis Cluster moved keys one at a time with per-slot MIGRATING/IMPORTING flags. Redis's own post
  lists what went wrong: clients got `-ASK` mid-slot; multi-key commands got `TRYAGAIN`; on a failure
  "Redis was left in a problematic state that needed to be resolved manually, and often led to data loss";
  "Replicas didn't always know a slot was migrating"; large keys timed out. Valkey's slides (Chinese; via
  the tool's translation) add: migration state was not persisted, and a source failover mid-migration left
  the new primary unaware the slot was migrating.
- New design in both projects: treat a slot move as **slot-level replication followed by a failover**.
  Source forks a snapshot of the slot, streams it, then streams the incremental writes; when the in-flight
  delta is below a configured threshold the source **pauses writes briefly**; the target takes ownership and
  broadcasts it; the source deletes the slot and paused clients get `MOVED`.
- Valkey: importing slots are "marked specially and hidden from read operations" on the target primary and
  its replicas; the target's replicas receive the staged data too; cancel = clear the staging area, because
  staged state was never announced to the cluster. Internal handshake verbs include REQUEST-PAUSE, PAUSED,
  REQUEST-FAILOVER, FAILOVER-GRANTED. Knob: `slot-migration-max-failover-repl-bytes` (pause once in-flight
  data is under a threshold; default is to wait until all in-flight mutations are sent).
- Numbers: Valkey reports 4.6x to 9.5x faster resharding (40 GB, 16 KB values); Redis reports 6 to 8 s vs
  192 to 219 s and far fewer redirects. Both are vendor benchmarks on one setup.

**URLs.** https://valkey.io/blog/atomic-slot-migration/ ; https://valkey.io/topics/atomic-slot-migration/ ;
https://redis.io/blog/atomic-slot-migration/ ;
https://valkey.io/events/keyspace-beijing-2025/./slides/Valkey-Cluster-Atomic-Slot-Migration.pdf .
Code: https://github.com/valkey-io/valkey (BSD-3-Clause per repo page). Redis licence not checked.

**How it could apply.**
- This is independent convergence on SNC's existing structure: copy ahead while the source serves, hidden
  staged copy at the destination (SNC's STAGED), short write pause (SNC's SEALED window), single ownership
  switch. CONFIRMED (in those systems) that this shape removes the mid-slot client-visible states; that it
  validates SNC's protocol is HYPOTHESIS.
- Concrete idea for S2: Valkey's seal trigger is **bytes of un-sent delta below a threshold**, measured at
  the source from its replication buffer. SNC's S2 rule is `Δ ≤ ρ · W_window` measured by the driver across
  rounds. A source-side "delta since SINCE, in bytes" gauge is a cheaper and tighter signal than a
  driver-timed round. HYPOTHESIS.
- Concrete idea for S3: both systems run the snapshot and the live delta as **two concurrent streams**
  (Redis opens a second connection so the destination receives both in parallel), instead of repeated
  walk/diff rounds. SNC's WAL already is a per-shard change stream with LSNs; S3's `WALK ... SINCE` could be
  replaced or complemented by tailing the source shard's WAL filtered by slot from the copy-ahead's start
  LSN. That also makes deletions visible to the delta, which S3 as written cannot do ("Deletions are never
  visible to a delta"). HYPOTHESIS; it must respect "durable state only" and the incarnation rule in 3.5.
- Warning they could not give me: neither the blog posts nor the topic page describe what happens if the
  source or target primary fails during the pause/handoff, or if the ownership broadcast is lost. Valkey's
  ownership switch goes over the gossip cluster bus, which is weaker than SNC's placement CAS. UNRESOLVED
  from these sources; the slides point to Valkey PR #1949, which I did not read.

**Read level.** READ (two Valkey pages, Redis post); slides READ via translation; PR #1949 and Redis
PR #14414 not read. A Redis issue I opened for failure cases (redis/redis#11304) turned out to be an
unresolved user question and is not evidence of anything.

---

## Lead 3. Squall (H-Store): live reconfiguration in a partition-per-core, single-threaded engine, with measured unit sizes

**SNC problem.** S1's unit bound (`--move-unit-us` about 1 ms, `--move-unit-bytes` 1 MiB), S2/S3 design, and
"what happens to checkpoints during a move". H-Store is the closest published engine shape to SNC:
one single-threaded executor per partition, in-memory, command log plus snapshots.

**What the source says** (Elmore et al., SIGMOD 2015).
- Destination-first with pulls: after an init transaction, transactions are scheduled at the destination;
  a transaction needing data not yet moved triggers a **reactive pull** that blocks both partitions for that
  tuple range; **asynchronous pulls** move the rest in chunks at lower priority.
- Each range is tracked NOT STARTED / PARTIAL / COMPLETE. Large ranges are pre-split into chunk-sized
  sub-ranges so one pull does not flip a whole range to PARTIAL.
- Tuning found empirically: chunk limit 8 MB (2 MB or less took "an unacceptably long time"; gains flat above
  10 MB); async pulls spaced at least 200 ms apart; reconfiguration split into 5 to 20 sub-plans with 100 ms
  between them so each source feeds one destination at a time.
- Fault tolerance: the primary must get acknowledgements from all its replicas before confirming a received
  chunk; "the DBMS suspends all of its checkpoint operations" during reconfiguration; a node that fails
  during reconfiguration cannot rejoin until it completes; after a crash, recovery reloads the last
  checkpoint, **re-runs the migration**, and replays the command log.
- Results: no downtime vs 5 to 30 s halts for stop-and-copy and Zephyr+; about 30% throughput drop at the
  start of a YCSB rebalance; TPC-C throughput oscillated because pulls of 500 to 2000 ms blocked partitions;
  contraction took about 4x longer than stop-and-copy.

**URL.** https://cs.uwaterloo.ca/~kdaudjee/courses/cs848/papers/squall.pdf (paper; no code read).

**How it could apply.**
- Two published systems (Squall, Styx) that chose pull-on-demand both had to **suspend checkpoints during
  the move** and both recover by redoing the migration. SNC's design keeps checkpoints and WAL semantics
  unchanged during a move because staged records are ordinary logged objects in a foreign slot. That is a
  real differentiator worth stating in the Styx review, and worth a test: checkpoint + crash in every move
  phase (the A-T plan in MIGRATION_STAGING 13 may already cover it; I did not check each test). HYPOTHESIS.
- Squall's "ack from all replicas before confirming a chunk" is the same rule as SNC's "STAGED is written
  after every staged record ... durable only once they are". CONFIRMED as the same class of rule.
- The measured lesson that a 500 to 2000 ms blocking pull makes a single-threaded partition's throughput
  oscillate is direct support for S1's 1 ms / 1 MiB unit bound, and a warning for S3's FETCH (`B_req`):
  size it by time on the shard thread, not only by bytes. Squall's 8 MB sweet spot is for its network pull,
  with a 200 ms gap; SNC should measure its own curve instead of adopting the number. HYPOTHESIS.

**Read level.** READ.

---

## Lead 4. Megaphone: migrate in many small timestamped steps; the next step starts only when the last one finished

**SNC problem.** S2's loop-termination rules and the `E_MIGRATING` budget; moving many slots (rebalance)
without a latency cliff; memory bound during a move (MIGRATION_STAGING 10).

**What the source says** (Hoffmann, Lattuada, McSherry, Kalavri, Liagouris, Roscoe; PVLDB 12, 2019).
- State is divided into a fixed number of bins; a migration is a stream of (time, bin, new owner)
  configuration updates. Strategies: all-at-once; **fluid** (one bin at a time, next only after the previous
  completes); **batched**.
- Measured: all-at-once produced latency spikes over 2 s on NEXMark Q4 where batched stayed around 100 ms;
  the paper's summary is that the fine-grained strategies meet "latency targets 10-100x lower than
  all-at-once" at similar throughput. All-at-once added about 30 GiB of memory during a migration (workers
  queue serialized state faster than the network drains it); fluid/batched stayed flat, because they
  "only perform another migration once the previous is complete", which the authors call a simple form of
  flow control.
- Costs: migration takes longer; steady-state overhead rises noticeably at 2^16 bins; bin count fixed at
  start (split/merge left as future work).

**URL.** https://arxiv.org/pdf/1812.01371 (paper).

**How it could apply.** SNC has 4,096 slots (top 12 bits of the hash, AFR-D-12), close to Megaphone's
2^12-bin sweet spot. For any future multi-slot rebalance, the transferable rule is "one slot per
(source, destination) pair in flight; start the next only on the previous slot's ACTIVE", which bounds both
the E_MIGRATING exposure and staging memory without a new mechanism. CONFIRMED (Megaphone measured it);
transfer to SNC is HYPOTHESIS. It also argues against ever batching many slots into one seal.

**Read level.** READ.

---

## Lead 5. Netherite: the outbox/dedup-vector follow-up design, and why they turned global speculation off

**SNC problem.** `TRANSFERS.md` (durable follow-ups, per-object outbox/inbox), AFR-G-19 / AFR-D-04 ordering
scope, AFR-R-04 (cross-shard overtaking), `CROSS_NODE_EXCHANGE_DESIGN.md`.

**What the source says** (Burckhardt et al., PVLDB 15, 2022).
- Fixed, small number of partitions ("typically 12-32"); instances hash to a partition. Partition state =
  instance states + **input-queue position and a dedup vector** (last processed position from each remote
  partition) + per-instance message buffers + **outbox** + pending tasks; all of it in one commit log
  (FasterLog) and FasterKV checkpoints.
- Cross-partition messages go to the outbox and are sent "only after the producing event has been persisted
  in the commit log"; removed once acknowledged; resent after a crash; the receiver's dedup vector drops
  duplicates. Ordering is per (sender partition, receiver partition) and relies on the ordered queue.
- **Local pipelining** (run the next item before the previous is durable) is kept; **global pipelining**
  (send to other partitions before durable) was built, then disabled: it "requires significant coordination
  during recoveries". Measured benefit of pipelining was only 0.4 to 6% throughput; batching (group commit)
  gave 4.4x to 71.6x fewer storage requests.
- Partition move = shut down, recover on another host from storage; "at most one host" by storage leases.

**URL.** https://www.vldb.org/pvldb/vol15/p1591-burckhardt.pdf

**How it could apply.**
- AFR-D-04: Netherite's dedup is a **per (origin partition, destination partition) position**, which is
  exactly the "per (origin, shard)" scope AFR-D-04 recommends, and it gets exactly-once and FIFO for
  follow-ups from one small vector per partition rather than per-object inbox entries. SNC keeps dedup in
  each object's inbox (`{from, seq, ok}`), bounded at 64 per account. A per-(origin shard, destination shard)
  durable sequence + dedup vector would make cross-shard FIFO structural (overtaking as in AFR-R-04 becomes
  detectable as a gap) and remove the `forget`/`query` round trips. Cost: the vector must move or be
  re-derived when a slot moves or the shard count changes, which SNC's per-object entries avoid ("move with
  the object on a shard-count change"). HYPOTHESIS, and a real trade-off, not a recommendation.
- Evidence against a tempting optimisation: SNC already sends remote follow-ups only after the emitting
  record is durable (TRANSFERS "Remote target"). Netherite tried relaxing that and backed it out for
  recovery complexity with single-digit-percent gains. CONFIRMED (in Netherite); supports keeping SNC's rule.

**Read level.** READ.

---

## Lead 6. Durable Objects "output gates": one rule that closes a whole class of early-visibility bugs

**SNC problem.** README known gap: "a fenced primary can still serve reads that skip the durability wait";
acknowledgement stages (APPLIED vs LOCAL_DURABLE vs HA_DURABLE); invariant 16.

**What the sources say** (Kenton Varda, Cloudflare blog, 2021 and 2024).
- Output gate: while a storage write is in progress, "any new outgoing network messages will be held back
  until the write has completed"; this covers client responses and outbound requests to other services. If
  the write fails, the held messages are replaced with errors and the object restarts.
- So the application runs ahead on in-memory state (writes return at once), but **nothing that depends on
  unconfirmed state leaves the object**, including a *read* response computed after an unconfirmed write.
- Input gate: no new events delivered while a storage operation is pending.
- SQLite-backed objects: each commit is forwarded to five followers and confirmed when three acknowledge;
  WAL batches go to object storage every 10 s or 16 MB. A replacement instance may start only after the old
  one is dead **or at least three of five followers have been told to stop confirming its writes**.
  A full snapshot is uploaded when the log since the last snapshot exceeds the database size (bounds replay
  and storage to about 2x).

**URLs.** https://blog.cloudflare.com/durable-objects-easy-fast-correct-choose-three ;
https://blog.cloudflare.com/sqlite-in-durable-objects (design posts; no code).

**How it could apply.**
- The output gate is a uniform statement of something SNC enforces case by case (emit waits for durability;
  durable acks wait). Stated as one rule, "no response and no follow-up computed from state above the
  durable (or HA-durable) LSN leaves the shard", it also covers the known gap: a read on a primary that has
  been fenced can never be answered, because its durability wait can no longer be satisfied by the standby.
  The mechanism is a per-response "depends-on LSN" compared to the shard's confirmed LSN, which SNC's
  `last_lsn` per object already supplies. HYPOTHESIS; it adds latency to reads of recently written objects
  in durable modes, which must be measured.
- Cloudflare's fencing-by-acceptors ("tell a majority of followers to stop confirming") is the same idea as
  SNC's sync-standby term fencing; no new mechanism. CONFIRMED as same class.
- The "snapshot when log > database size" rule is a workload-adaptive checkpoint trigger; see Lead 7.

**Read level.** READ (both posts). The 2021 post describes 2021 behaviour.

---

## Lead 7. Continuous checkpointing paced by WAL volume (Haubenschild, Sauer, Neumann, Leis; SIGMOD 2020)

**SNC problem.** `CHECKPOINT_BACKPRESSURE_DESIGN.md`: trigger is a wall-clock interval (`--checkpoint-s`),
all 8 shards `fdatasync` within about 1 ms of each other, WAL flush goes from 0.05 ms to 12 ms; options B
(paced walk), C (bounded writeback), D (staggered sync), 7.3 (target completion time and hard maximum age);
recovery-time bound.

**What the source says.**
- The buffer pool is split into S shards; one **checkpoint increment** writes one shard's dirty pages,
  round-robin. Pacing rule: "An increment is triggered whenever 1/S of the configured log limit is moved to
  the second stage of the log." (Example: 20 GB WAL limit, S = 10: every 2 GB of WAL triggers one increment.)
- Consequence stated by the paper: "the WAL volume will stay stable at its configured size", so recovery
  work is bounded by a configured number of bytes; and time-based policies "fail to adapt to changes in the
  workload".
- Measured: steady 850k txn/s while writing 1.7 GB/s of WAL plus over 1 GB/s of checkpoint pages; recovery
  of a 100 GB WAL in 38 s with 40 threads. Their SiloR-style baseline's checkpointer fell behind, its log
  grew to 180 GB and it ran out of memory at 66 s.

**URL.** https://db.in.tum.de/~leis/papers/rethinkingLogging.pdf (paper; no code read).

**How it could apply.**
- SNC already has the structure: checkpoints are per shard and "parts may become durable at different
  times, safely" (CC-5). What it lacks is the trigger. Replace "every N seconds, all shards" with "shard s
  starts its walk when stream s has written `L/k` bytes since its last `start_lsn[s]`", and D's token keeps
  the final syncs apart. That turns 7.3's "hard maximum age" from a time into a WAL-byte budget, which is
  the quantity recovery time actually depends on, and it staggers shards for free under uneven load.
  HYPOTHESIS. One catch specific to SNC: the commit point is one superblock for the whole node, and WAL of
  stream s is reclaimable only after a commit that includes a part for s; so either commits become more
  frequent (each naming the newest durable part per shard) or the manifest must allow parts from different
  checkpoint sequences. That is a format change (AFR-D-06) and needs its own CC-5 argument. UNRESOLVED.
- The SiloR-baseline failure is the same failure SNC measured (checkpoint cannot keep up, backlog grows,
  admission collapses). CONFIRMED as the same class of problem.

**Read level.** READ.

---

## Lead 8. CPR (FASTER) and the cost of "transactionally consistent" checkpoints; fold-over vs snapshot

**SNC problem.** Option F (incremental or COW checkpoints, deferred) and B2 (incremental `begin` snapshot;
the one-step ID copy costs about 50 ms per shard for 625,000 IDs).

**What the source says** (Prasaad, Chandramouli, Kossmann; SIGMOD 2019).
- CPR gives each session its own commit point instead of one global instant; a checkpoint moves the store
  from version v to v+1 through phases prepare, in-progress, wait-pending, wait-flush. In in-progress the
  rule is "not to let the thread modify any record of version ≤ v in-place": the first write to a v record
  copies it (copy-on-write at record granularity), so the v image stays intact with no stop-the-world step.
- Two commit styles. **Fold-over**: incremental, "only data that changed since the previous commit is
  written out", but it "forces a copy-on-update for every record after a commit". **Snapshot**: writes all
  volatile records to a separate file each time; no copy-on-update afterwards, wasteful if frequent.
- FASTER measured: phases other than the flush lasted about 5 ms each; 6 s to write 14 GB.
- Motivation numbers: adding a WAL to FASTER dropped throughput from over 150M to about 15M ops/s.

**URLs.** https://microsoft.com/en-us/research/uploads/prod/2019/01/cpr-sigmod19.pdf?lang=fr_ca (paper);
https://db.cs.cmu.edu/wordpress/wp-content/uploads/2019/03/Concurrent-Prefix-Recovery.pdf (slide summary).
FASTER code and licence not checked.

**How it could apply.**
- B2: SNC's `begin_checkpoint` copies every live ID in one step to fix the membership of the checkpoint.
  CPR's version stamp removes that step: bump the shard's checkpoint version (O(1)); the walk visits objects
  in map order; an object created after the bump carries v+1 and is skipped; an object deleted or changed
  before the walk reaches it is covered by the WAL (CC-2) exactly as today. On a single-threaded shard none
  of CPR's latches or epochs are needed. The subtle part is CC-1 (coverage of objects live at begin and not
  mutated): a walk over a hash map that rehashes or relocates during the walk can miss an untouched object.
  S1 already solved the same problem for migration ("walking the shard map in bounded units",
  MIGRATION_STAGING 3.4); the same cursor could serve the checkpoint. HYPOTHESIS; needs the T13-style test.
- F: the fold-over/snapshot trade-off is the precise cost model for incremental checkpoints. SNC's WAL
  records are already full post-op images, so a "fold-over" checkpoint in SNC is roughly "the WAL since the
  last full part *is* the delta"; the open question is only reclamation and replay length. That supports
  keeping F deferred and attacking recovery time through Lead 7's trigger first. HYPOTHESIS.
- CPR's reason for existing (avoid a WAL) does not apply: SNC is log-first by contract.

**Read level.** READ (paper via extraction), slides READ.

---

## Lead 9. Restate: fencing through the log, and trim-gap as a first-class failure

**SNC problem.** Term fencing and promotion; WAL retention for standbys and seeds ("Segments a standby or
seed may still need are kept, up to the retention budget"); what a lagging replica does when the log it
needs is gone; partition-count change.

**What the sources say.**
- A new partition-processor leader gets a strictly increasing epoch from the control plane and **appends an
  epoch-bump record to the log**. The old leader steps down at the exact point it reads that record;
  records carrying a lower epoch after the bump are ignored. "the highest epoch will win, and late events
  are consistently ignored." Fencing is therefore a position in the log, not a timeout or a side channel.
- The log ("Bifrost") is segmented: reconfiguration seals the active segment and starts a new one with
  possibly different replicas (design "based on a mix of Delos (Virtual Consensus) and LogDevice").
- State (RocksDB) is derived from the log; snapshots go to object storage; the log is trimmed to the
  **archived LSN**. A processor whose state is behind the trim point with no reachable snapshot stops with
  "Shutting partition processor down because it encountered a trim gap in the log." Operators get knobs:
  snapshot interval by time and by records applied, number of retained snapshots (trim follows the oldest),
  and a trim delay for geo setups.
- Only keys are addressable, "to allow changing the number of partitions without losing consistency"; the
  procedure is not described.

**URLs.** https://restate.dev/blog/the-anatomy-of-a-durable-execution-stack-from-first-principles/ ;
https://docs.restate.dev/server/snapshots.md . Code: https://github.com/restatedev/restate (the repo page as
fetched shows a License link but not the licence name; **licence not verified**).

**How it could apply.**
- "Trim gap" is the name for a state SNC can reach (a standby or seed falls behind the retention budget).
  Restate's answer is fail-stop with a named error plus an explicit "archived LSN" that reclamation must not
  pass. SNC's CC-5 covers the checkpoint side; the lesson is to make the *reader's* side explicit too: a
  standby that finds a gap must refuse with a named status and re-seed, never continue. `docs/REPLICATION.md`
  ("Retention") already states the rule in prose: "A standby that has been away so long that its gap is gone
  has to be reseeded." I did not check the code or tests for how the gap is detected and reported, so
  whether SNC fails closed with a named error here is UNRESOLVED (worth an adversarial check).
- Epoch-bump-in-the-log is the same idea as the per-record terms proposed under AFR-D-06 (PROPOSED format
  item: "per-record terms", "a term on every replication frame"). Restate is production evidence that
  putting the term in the stream makes the fence a deterministic log position for every reader, including
  recovery. CONFIRMED (in Restate); supports the D-06 proposal. HYPOTHESIS for SNC.
- Since the planned RESTATE review is about the scheduler layer, note these two points belong to Core
  (log/fencing), not to that review's scope.

**Read level.** READ (both pages). Bifrost internals, shuffler dedup and repartitioning: not covered by the
pages I read.

---

## Lead 10. Schema and format evolution of long-lived state: four concrete policies

**SNC problem.** AFR-D-09 (schema evolution: refuse / upgrade functions at recovery / lazy per-object
upgrade), AFR-D-06 (N/N-1, explicit versions), AFR-G-10 (replay copies `schema_ver` without comparing it),
AFR-R-32 (superblock with unknown `format` skipped as damaged).

**What the sources say.**
1. **SpacetimeDB commit log** (documented format). 10-byte segment header: magic, format version byte,
   checksum-algorithm byte. Rules: "Software must reject segments with a format version higher than what it
   supports."; v1 software reads v0; v1 added an `epoch` (replication term) to every commit, with epoch 0
   meaning single-node so a single-node log can become replicated without a format change; "The commitlog
   writer must reject any attempt to set the epoch to a value smaller than the current epoch." Torn tail:
   the last segment is verified and truncated to its last valid commit; "Every other detectable
   inconsistency is considered a fatal error." Replay of reducer inputs needs the WASM module in effect at
   that offset, so module code and system-table schema are stored in the log itself.
   URL: https://spacetimedb.com/docs/reference/internals/commitlog . Code:
   https://github.com/clockworklabs/SpacetimeDB , Business Source License 1.1 per its README (converts to
   AGPL v3 with a linking exception later; exact change date not shown on the page). BSL is **not** an
   open-source licence: read the docs, not the code, unless the owner clears it.
2. **Orleans.** Its own docs say the built-in serializer is for messages and that for stored state "We
   recommend configuring a version-tolerant serializer, such as Protocol Buffers, for persistent data."
   Version-tolerance rules are protobuf-like: stable numeric field ids, add/remove fields allowed, type
   changes forbidden except numeric widening, type aliases so a rename does not break stored data. Grain
   *interface* versioning exists, but "The versioning of grain state is out of scope."
   URLs: https://learn.microsoft.com/dotnet/orleans/host/configuration-guide/serialization ;
   https://learn.microsoft.com/en-za/Dotnet/orleans/grains/grain-versioning/grain-versioning .
3. **Akka/Pekko Persistence.** A catalogue of evolution cases with a technique each: add field (tolerant
   format + default), rename (IDL field ids, or versioned manifest + adapter on read), remove a type
   (serializer recognises the old manifest and returns a tombstone "without actually having to delete
   them"), split one record into several (adapter on read). Principle: transform on read so the system can
   "continue operating without large scale migrations". Every stored record carries a serializer id and a
   manifest string (type + version).
   URL: https://pekko.apache.org/docs/pekko/1.0/persistence-schema-evolution.html (Apache-2.0 project; I
   read docs only).
4. **TigerBeetle.** Multiversion binary: one executable embeds past releases; a replica swaps the file,
   the cluster's primary coordinates the switch once enough replicas (total minus one, per the page's
   footnote) have it, and the switch happens **at a checkpoint**: "the previous version checkpoints to the
   new version". The page does not explain the determinism argument or format guarantees.
   URL: https://docs.tigerbeetle.com/about/internals/upgrades (docs only; licence not checked).

**How it could apply.**
- AFR-D-09: three independent systems land on "version-tagged records + upgrade on read", i.e. the *lazy
  per-object upgrade* option, not SNC's current recommendation of "upgrade functions run at recovery".
  SNC-specific reason this matters: SNC logs full post-op images, so an object upgraded lazily is rewritten
  in the new schema by its next mutation and by the next checkpoint image, with no separate migration pass;
  an eager pass at recovery makes recovery time scale with total objects times upgrade cost. Counter-point:
  lazy upgrade means every binary must keep every old decoder until a checkpoint proves no old-version
  object remains (the manifest's type catalog can record the minimum schema version present). HYPOTHESIS;
  owner decision either way.
- AFR-R-32 / AFR-G-50: SpacetimeDB's rule (reject a higher format version; never treat it as damage) is
  exactly the fix AFR-R-32 names. CONFIRMED as the same rule.
- AFR-D-06 "per-record terms": SpacetimeDB's "epoch 0 = single node" shows how to add the term to the
  record header once and avoid a second format change when a group goes from 1 to 2 nodes. HYPOTHESIS.
- AFR-D-06 N/N-1: TigerBeetle's "switch version at a checkpoint boundary" gives a clean cut for SNC: a new
  binary may *read* format N-1 everywhere but starts *writing* format N only from a checkpoint commit that
  records the format in the superblock, so a WAL stream never mixes formats within one checkpoint interval
  and rollback before that commit is trivial. HYPOTHESIS.

**Read level.** READ for all five pages (each is documentation, not source code).

---

## Lead 11. Directory/ownership hand-off patterns: Orleans v9 range transfer, Akka sharding, Temporal range ID

**SNC problem.** Invariants 3, 11 to 13, 17; AFR-D-12 (slot hash freeze); the STUCK state after a lossy
promotion at the destination ("until a repair (not built)"); README 1.6 suggested Akka as an addition.

**What the sources say.**
- **Orleans v9 grain directory** (now strongly consistent by default). Consistent hash ring, 30 ranges per
  silo; every request carries the caller's membership-view number and mismatches force a resync and retry.
  Range hand-off on a view change: (1) previous owner **seals the range and snapshots it**, (2) new owner
  applies the snapshot, (3) new owner serves, (4) previous owner deletes. If the owner crashed or views were
  skipped, hand-off is abandoned and the new owner **recovers by querying all active silos for their
  registrations** and rebuilding the range. The older eventually consistent directory "was superseded".
  URL: https://learn.microsoft.com/en-us/dotnet/orleans/implementation/grain-directory
- **Akka/Pekko Cluster Sharding.** Rebalance: coordinator tells all regions, they buffer; the owner stops
  every entity; then the shard is re-homed. "the state of the entities are not transferred or migrated";
  delivery is at-most-once. The docs warn that with automatic downing a partition lets each side start its
  own copy of a shard; the fix is an external **lease per shard** ("If a shard can't acquire a lease it will
  remain uninitialized"). Changing `extractShardId` (the id-to-shard function) "will require a full cluster
  restart". Remember-entities: "not recommend using it with more than 10000 entities per shard".
  URLs: https://doc.akka.io/docs/akka/2.5/cluster-sharding.html ;
  https://pekko.apache.org/docs/pekko/1.0/typed/cluster-sharding-concepts.html
- **Temporal** (forum answer by a maintainer, 2020, not official docs): workflow id hashes to one of a
  number of shards "fixed during cluster lifetime"; gossip membership "can lead to situations when more than
  one host believes that it owns the shard"; safety comes from making every database update "a conditional
  update on the so-called range-id value".
  URL: https://community.temporal.io/t/understanding-temporal-internals/569

**How it could apply.**
- AFR-D-12: Akka, Temporal, Megaphone, Netherite and Redis/Valkey all treat the id-to-slot function and
  slot count as immutable for the life of the data (Temporal's maintainer says changing it needs "very
  complicated" migration; Akka requires a full restart). Scylla is the counter-example (tablet split/merge
  at 2x / 0.5x of a target size) but it splits token *ranges*, not the hash. That is five systems' practice
  behind D-12's recommendation to freeze the function now. CONFIRMED as common practice; it does not prove
  XXH3-64 is the right function.
- STUCK repair: Orleans's fallback is a worked example of repair-by-inventory: when the clean hand-off
  cannot be proven, rebuild the authoritative record from what every live member actually holds, under a
  lock that blocks serving. For SNC the analogue would be a repair verb that, with the slot unserved
  everywhere, collects `(count, digest, move id)` for the slot from every group member and lets the operator
  (not the system) pick. Orleans can do it automatically only because a directory entry is soft state;
  SNC's is acknowledged data, so it must stay manual. HYPOTHESIS.
- Akka's history (duplicate shards under split brain, patched with an external lease) supports invariant
  14's corollary that ownership must be proven against a linearizable authority at the moment of serving,
  which SNC's serving proof already does. CONFIRMED as the same class of failure.

**Read level.** READ (all four pages). Temporal's fencing detail comes from a forum post that points to a
video I did not watch: PARTIAL for mechanism.

---

## Lead 12. Recovery time: command log vs image log (VoltDB), and where SNC sits

**SNC problem.** Recovery time; WAL format decision (full post-op images) under AFR-D-06; the planned
SpacetimeDB comparison.

**What the source says** (Malviya, MIT thesis "Recovery algorithms for in-memory OLTP databases").
- Command logging (log the transaction name and parameters, re-execute on recovery) vs ARIES-style
  row-image logging in VoltDB. Runtime: command logging about 1.5x ARIES throughput on TPC-C; ARIES logs
  about 10x more bytes per TPC-C transaction. Recovery: ARIES replay 1.5x (TPC-C) to about 5x (Voter)
  faster, because command logging "must actually re-execute each transaction". Conclusion: prefer command
  logging "unless recovery time is unusually important".
- VoltDB snapshots are copy-on-write and non-blocking; indexes are not in the snapshot and "must be rebuilt
  at start-up".

**URL.** https://dspace.mit.edu/bitstream/handle/1721.1/75716/820020348-MIT.pdf?sequence=2

**How it could apply.** SNC is on the image-log side (CC-2: "full post-op image"), so it pays log volume
and gets fast, re-execution-free, version-rule-idempotent replay. SpacetimeDB's log stores reducer inputs
*and* row mutations, and says replaying inputs needs the module code of that offset. Two consequences for
SNC: (1) the image log is what makes Lead 10's lazy schema upgrade and recovery onto a different shard
count simple, since replay never runs application code; that is a reason to keep it, recorded with a
source; (2) like VoltDB, SNC rebuilds its secondary index at recovery (Recovery step 4), so index rebuild,
not WAL replay, may dominate restart at scale. I have no SNC measurement separating the two. UNRESOLVED;
worth one timing split in the next recovery benchmark.

**Read level.** READ. The thesis is internally inconsistent about parallel replay (the tool flagged it).

---

## Smaller notes (not full leads)

- **ScyllaDB tablets** (shard-per-core engine). Confirmed from docs: a tablet moves as a unit by streaming
  whole SSTable files after flushing memtables; all transitions are serialized through the Raft group-0
  topology coordinator, whose state is in the replicated state machine so a new coordinator "resumes from
  where the previous one stopped"; tablets split when average size exceeds 2x target and merge under 0.5x;
  cross-shard (intranode) migration exists. The coordinator pattern matches SNC's stateless driver over the
  placement machine. I could **not** reach the stage-by-stage migration design (the
  write-both/read-old style stages and barriers); see failures.
  URLs: https://docs.scylladb.com/manual/master/architecture/tablets.md ;
  https://scylladb.com/2024/06/17/how-tablets ;
  https://www.scylladb.com/2024/06/18/scylladbs-safe-topology-and-schema-changes-on-raft/ . Licence not
  checked. READ for these pages.
- **Orleans live grain migration** (7.2+): in-memory state is carried in a dehydration context and the
  grain moves when idle (`MigrateOnIdle`). Page gives no detail on in-flight messages. Not useful for slot
  moves; possibly for a future dormancy design.
  URL: https://devblogs.microsoft.com/dotnet/?p=51767 . READ.
- **KeyKOS.** The paper I could reach says only that system-wide checkpoints run "every few minutes" and
  that the kernel "keeps no internal state ... which cannot be re-constructed from the checkpoint
  information". The detailed checkpoint paper (Landau) was not reached. No concrete lesson extracted.
  URL: https://pdos.csail.mit.edu/6.828/2009/readings/keykos-osr.pdf . PARTIAL.
- UNVERIFIED RECALL (not confirmed at a source in this run; do not rely on it): ScyllaDB's tablet migration
  uses stages in which writes go to both old and new replicas before reads switch, each followed by a
  cluster-wide barrier that waits for requests using the old topology version to drain. If true, the
  "barrier" is the analogue of SNC invariant 17 (epoch adopted node-wide before replay for it begins).

---

## Cross-cutting observations (my inferences, all HYPOTHESIS)

1. On migration, the systems split into two families. **Ownership-first, pull later** (Squall, Styx):
   near-zero unavailable window, but state is split across owners mid-move, checkpoints are suspended, and a
   failure means redoing the move. **Copy-first, ownership-last** (Valkey 9, Redis 8.4, Scylla tablets,
   SNC): a short write pause, but one owner at every instant and normal durability throughout. The two
   systems that most recently redesigned (Valkey, Redis) moved *to* SNC's family after a decade of
   production pain with partial ownership. For a correctness-first project this is the strongest outside
   support found for the existing `MIGRATION.md` order.
2. For follow-ups, the common production design (Netherite; Restate by description) is partition-level
   outbox + per-sender dedup position, not SNC's per-object inbox entries. SNC's choice has a real benefit
   (entries move with the object) and a real cost (per-object bounds, `forget`/`query` traffic, no
   structural FIFO). AFR-D-04 is the place to weigh it.
3. For checkpoints, the transferable ideas are about *when* (WAL-byte trigger, Lead 7; "log bigger than
   state", Lead 6) and *membership without a stop* (version stamp, Lead 8), not new formats.
4. For schema evolution, practice elsewhere is upgrade-on-read with version tags on every record, and
   "reject, never reinterpret" for unknown format versions.

## Not investigated (out of time, or excluded)

Boki, Beldi, Faasm, Anna, Cloudburst (beyond the lineage doc), Rama, Convex, Noria/Readyset, Redpanda
partition movement, DBOS, Twizzler, EROS checkpointing papers, FoundationDB. Agent frameworks excluded by
the brief.

## Could not reach / only partly read

- **GitHub API** (`gh api`) is not enabled for outside repositories in this session; I could not list or
  read files inside scylladb, valkey, restate or others via the API. Repo front pages were fetched as web
  pages only.
- **ScyllaDB tablet migration stages and barriers**: three searches did not surface the developer design
  document; the two blog posts and the architecture page do not describe stages. Not read.
- **Valkey PR #1949 and Redis PR #14414** (where failure handling during the hand-off would be): not read.
  The Valkey/Redis pages I read do not describe source/target failure during the pause.
- **valkey-io/valkey issue #587**: read; it is an earlier "server driven slot migration" proposal, closed
  into #23, with no atomic-migration failure analysis. Issue #23 itself not read.
- **redis/redis issue #11304**: read; an unresolved user question, not evidence.
- **Styx migration paper**: characters 100,000 to 113,275 not read. The dissertation on arXiv
  (https://arxiv.org/pdf/2512.17429) was only reachable for its first 100,000 characters, which did not
  include the migration chapter; I used the journal paper instead.
- **Restate licence**: the repo page as fetched shows no licence name. Not verified. Bifrost internals,
  the cross-partition "shuffler" dedup, and repartitioning are not covered by what I read.
- **SpacetimeDB**: snapshot format not documented on the page read; BSL change date not shown.
- **TigerBeetle upgrades page**: does not cover how the switch point is agreed or format guarantees.
- **CPR slides** list four phases where the paper lists five for FASTER; I used the paper.
- **KeyKOS/EROS checkpoint details**: only the overview paper reached.
- **Temporal**: official architecture docs not read; range-ID fencing is from a 2020 forum post.
- **Orleans**: the superseded eventually consistent directory's duplicate-activation behaviour is not
  described on the page read.
- All quotes come through a summarising fetch tool (see "How to read this file").
