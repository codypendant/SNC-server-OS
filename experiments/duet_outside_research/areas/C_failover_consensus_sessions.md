# Area C: replication, failover, witnesses, leases, client sessions across slot moves

Research worker report, 2026-12-19. SNC repo read at `c3fd023d` (read-only clone).
SNC docs read first: `docs/RETRIES.md` (whole), `docs/PAXOS_BALLOTS.md` (sections 1-8), `docs/REPLICATION.md`
(witness and lease parts, by grep), `docs/CORE_CONTRACTS.md` (sections 6, 7, 10 by grep), `docs/SNC_GUARANTEES.md`
rows AFR-R-09..14, 19, 20, 28, 29, 31 and decisions D-01, 03, 08, 10, 11, 13, 14, `docs/AFR_001_SAFETY_ANALYSIS.md`
(clock lines by grep), `docs/handoff/REVIEW_QUEUE.md` (c4 rows), `docs/prior_art/POSTGRES_LMDB_KAFKA_RAFT.md` (head).
`docs/MIGRATION.md` was only grepped for sessions, not read through.

## How to read the labels

- **Read level.** READ(WF) = I fetched the source itself and the relevant part was read, but through the WebFetch
  tool, where a helper model extracts the text. Quotes are therefore **not byte-verified** (same caveat the repo's
  own prior-art notes use for "(WF)"). PARTIAL = only part of the source was reached. SNIPPET-ONLY = search result
  only, unverified. UNVERIFIED RECALL = my background knowledge, not confirmed at a source.
- **Application label.** CONFIRMED = the source itself says the technique solves that class of problem (in its own
  system). HYPOTHESIS = my inference that it transfers to SNC. UNRESOLVED = open.
- A grep of `docs/` found no mention of RIFL, Viewstamped Replication, Paxos Quorum Reads, KIP-853, LeaseGuard,
  `commit_unknown_result` or the CockroachDB ambiguous-result error, so I treat these as new to the repo. (That is a
  grep result, not a full reading of every doc.)

---

## Lead 1. RIFL: the dedup record lives with the object and migrates with it (AFR-R-20, AFR-D-08, AFR-G-26)

**SNC problem.** `System.Session` records are keyed by (client, owner shard) and "do not move with slots"; after
`E_MOVED`, `ClusterClient` resends as new work in the destination's sequence space (CORE_CONTRACTS D-3). D-08 is
undecided between moving sessions and refusing as IN-DOUBT.

**What the source says** (Lee et al., "Implementing Linearizability at Large Scale and Low Latency", SOSP 2015):
- A completion record holds the RPC id, **an object identifier**, and the result. It is made durable "in an atomic
  fashion along with any side effects of the operation" (in RAMCloud: a log entry appended atomically with the new
  object value). SNC already does the equivalent with the session image in the same WAL group.
- The system must "migrate each completion record to the same machine that stores the object." On arrival, the new
  server rebuilds its in-memory map from RPC id to record. For a multi-object operation "one of them is chosen as a
  distinguished object", chosen unambiguously so a retry picks the same one.
- Garbage collection is by client acknowledgement (`firstIncomplete`: the lowest sequence number still unanswered)
  plus client leases held by a lease server; a record is dropped only after the lease server confirms expiry. A
  request whose record was already collected gets STALE (an error), never a re-execution.
- Measured cost in RAMCloud: about 530 ns on a 13.5 µs durable write (under 4%); about 116 bytes per client.

**URL.** https://web.eecs.umich.edu/~manosk/assets/papers/rifl.pdf (paper; no code read).

**How it could apply.** The structural difference from SNC is the key of the record: RIFL's record names the
*object* it belongs to and tracks *per-RPC* ids, where SNC tracks one `last_seq` per (client, shard). A single
`last_seq` per shard cannot be split by slot: when slot S moves, the destination cannot tell whether seq 41 on the
old shard touched S. Two ways the RIFL idea could be fitted (both my inference):
(a) key the session by (client, slot) so the session object is in the slot's own hash range and the existing slot
mover carries it like any object (CORE_CONTRACTS says a shard-count change already "routes session records by their
own ID's slot"); or (b) keep (client, shard) but ship, with each moved slot, a per-client "in-doubt fence": the
source's `last_seq` for that client, so the destination can refuse (IN-DOUBT) any resend with `seq <= fence` whose
record it does not hold. (b) is D-08's "refuse" option made precise; (a) is the "move" option.
RIFL's STALE answer is also the same shape as CORE_CONTRACTS D-2 ("MUST NOT run a sequenced mutation whose session
it cannot prove ACTIVE").

**Label.** CONFIRMED that RIFL solves duplicate execution across migration in RAMCloud by migrating the record with
the object. HYPOTHESIS that (a) or (b) fits SNC; the cost of per-slot sessions (more records per client) is not
measured.

**Read level.** READ(WF).

## Lead 2. Kafka KRaft KIP-853 / KIP-856: a voter is (id, directory UUID), so a wiped disk is a different voter (AFR-R-19, AFR-D-13, AFR-D-11)

**SNC problem.** F9: a witness restarted with a deleted or restored state file breaks promises. Guard G1 catches a
missing file only; section 7 of PAXOS_BALLOTS is a design, and member replacement is undecided.

**What the sources say.**
- KIP-856 (rejected in favour of KIP-853, but it states the hazard): after a voter's disk is reformatted "it is
  possible for the cluster metadata partition to establish a leader with inconsistency or data loss"; the safe
  manual procedure needs the new voter to have "a superset of the previous voter's on-disk state" and is called
  "error prone".
- KIP-853 (state: Accepted): "Voters are required to have an ID and UUID." The directory id is generated once at
  format time and persisted in the metadata directory. Vote and BeginQuorumEpoch are answered `INVALID_REQUEST`
  when "the voter ID and UUID doesn't match the local ID and UUID." The leader tracks fetch progress per (ID, UUID).
  A replica restarted on a new disk comes up with a new UUID and an empty voter set, catches up as an observer, and
  is admitted only by an explicit AddVoter of the new (id, UUID), followed by RemoveVoter of the old pair. The
  quorum "shouldn't automatically update the directory id, since different values means that the disk was
  replaced." "For safety Kafka will only allow one voter change operation at a time."

**URLs.** https://cwiki.apache.org/confluence/display/KAFKA/KIP-853:+KRaft+Controller+Membership+Changes
(first 100,000 of 119,084 characters read) and
https://cwiki.apache.org/confluence/display/KAFKA/KIP-856%3A+KRaft+Disk+Failure+Recovery
Licence: Apache Kafka is Apache-2.0 (UNVERIFIED RECALL; I read the wiki pages, not the code or its LICENSE file).

**How it could apply.** Give each witness state directory a random identity written once at `--new-state 1`, record
(witness id, state UUID) in the witness-held group record that D-03 already calls for, and have every witness refuse
PREPARE/ACCEPT from, and not count replies of, a peer whose UUID is not the recorded one. That turns "deleted file,
wrong `--state` path, replaced disk, state copied from another witness" from an operator rule (E1) into a
protocol-level refusal, and it gives D-11/D-13 a concrete replacement procedure: the new (id, UUID') is added by a
compare-and-set membership change, one at a time, then the old pair is removed.
**It does not catch a restore from backup**: the restored file carries the old, recorded UUID. For that case a
further idea, which is mine and not from the KIPs: a per-start generation counter stored in the state file and
remembered by peers (highest generation seen per witness), so a witness that reappears with a lower generation is
refused. SNC already uses "node nonce plus generation" as an incarnation for data nodes (AFR_001_DURABILITY_DECISIONS,
E32). A restore that the witness then restarts cleanly from before any peer saw the newer generation would still
pass; I have not worked out the exact window.

**Label.** CONFIRMED (KIP-853 states the directory id is how disk replacement is told apart and gated behind
explicit membership change). HYPOTHESIS for the SNC fit and for the generation idea. UNRESOLVED: restore-from-backup
detection.

**Read level.** READ(WF), KIP-853 PARTIAL for its last 19,084 characters.

## Lead 3. Paxos Made Live, its disputed recovery rule, and Protocol-Aware Recovery: checks to run against PAXOS_BALLOTS section 7 (AFR-R-19, AFR-D-13)

**SNC problem.** Section 7's recovery rule (read the maximum version `H(m)` from a majority of the *other*
witnesses, abstain in instances up to `H(m)+1`) is unreviewed for production.

**What the sources say.**
- Chandra, Griesemer, Redstone, "Paxos Made Live" (PODC 2007): a replica that finds its disk empty tells a wiped
  disk from a first start by a marker left in GFS (an *external* record that it existed). It then "participates in
  Paxos as a non-voting member" and stays so until it "observes one complete instance of Paxos that was started
  after the replica started rebuilding its state", so that it "could not have reneged on an earlier promise". The
  authors note this could even allow not flushing writes immediately; they had not implemented that.
- E. Z. Yang's blog post and its comment thread dispute that rule: Yang says the algorithm as written is incorrect
  (he does not give the counterexample in the post); a commenter argues the rule is right but the paper does not say
  how a node can know an instance "started after" its recovery began when messages can be delayed. The thread ends
  without agreement.
- Alagappan et al., "Protocol-Aware Recovery for Consensus-Based Storage" (FAST 2018; I read the journal version):
  truncation and delete-and-rebuild are unsafe ("a node whose data is deleted could form a majority along with the
  lagging nodes, leading to a silent data loss"). It also says the mark-non-voting approach is unsafe because "a
  corrupted node deletes all its state including the promises". Node-unique metadata is singled out: "faulty
  metainfo cannot be recovered from other nodes" and "recovering metainfo obliviously from other nodes could
  violate safety"; their system keeps two local copies and crashes the node on a file-system metadata fault. Their
  CTRL recovery was correct in all 2,401 targeted log-corruption cases where the original LogCabin/ZooKeeper
  recovered in 46.

**URLs.** https://www.andrew.cmu.edu/course/15-440/assets/READINGS/paxos-made-live.pdf ;
https://blog.ezyang.com/2011/08/diskless-paxos-crash-recovery/ ;
https://dassl-uiuc.github.io/pdfs/papers/par-tos.pdf (first 100,000 of 106,625 characters read).

**How it could apply.**
1. The GFS marker is the same idea as lead 2: detection of "I existed before" must live *outside* the lost disk.
   SNC's G1 flag is a local-only version of it.
2. SNC's section 7 rule uses instance numbers, not time ("instances above `H(m)+1`"), which looks like it avoids the
   "started after" ambiguity the blog thread argues about. That is my reading, not a proof.
3. PAR's objection to mark-non-voting should be checked line by line against section 7 before D-13 is decided. I did
   not extract PAR's exact counterexample, so whether it applies to section 7 is open.
4. PAR's "two local copies of node-unique metadata, crash on metadata fault" is a cheap hardening for the witness
   state file against corruption (as distinct from rollback), which PAXOS_BALLOTS does not discuss.

**Label.** CONFIRMED that these sources treat acceptor-state loss as unsafe without a recovery protocol and that
the simple non-voting rule is contested. HYPOTHESIS for point 2. UNRESOLVED for point 3.

**Read level.** READ(WF) for all three; PAR PARTIAL for its last 6,625 characters.

## Lead 4. Viewstamped Replication Revisited: nonce-based recovery, and the reason a forgetful replica is unsafe (AFR-R-19, AFR-D-13; also AFR-G-23)

**What the source says** (Liskov and Cowling, 2012). A recovering replica sends RECOVERY with a fresh nonce to all
others; only replicas in normal status answer; it needs "at least f + 1 RECOVERYRESPONSE messages from different
replicas", including one from the primary of the latest view it learns of, and the nonce stops it combining answers
to an earlier recovery with a later one. "While a replica's status is recovering it does not participate in either
the request processing protocol or the view change protocol." The stated reason: if it "forgets that it prepared
some operation", a committed operation may be known to fewer than a quorum and be lost in a view change.
The client table records per client the latest request number and its result; a recovering client "fetches its
latest number from the replicas and adds 2 to this value". Reconfiguration is by epoch; replaced replicas keep
serving state transfer until they receive f'+1 EPOCHSTARTED messages.

**URL.** https://www.cs.princeton.edu/courses/archive/fall19/cos418/papers/vr-revisited.pdf

**How it could apply.** (i) Section 7's machine-listing read should carry a nonce generated for this recovery
attempt, so a reply to an earlier, crashed recovery attempt (or a delayed one) cannot be counted. Section 7 does not
mention this; whether the SNC verb already ties replies to a connection strongly enough is something I did not
check in `tools/paxos.h`. (ii) "Only replicas in normal status answer" maps to: a witness that is itself
`recovering` must not be counted in another witness's recovery read. Section 7 does not state this either.
(iii) The client-recovery rule (ask the replicas for the latest number) is one more option for AFR-G-23/D-05
(restarted client reusing a `client_id`).

**Label.** CONFIRMED for VR. HYPOTHESIS for (i) and (ii) as gaps in section 7 (I read the section, not the code).

**Read level.** READ(WF).

## Lead 5. Paxos Quorum Reads: a linearizable read that changes no acceptor state (AFR-R-31, AFR-D-13; D-01's "linearizable witness reads")

**SNC problem.** `PLACEMENT SYNC`, a read, persists a promise on every witness and can starve writers
(`read_linear` takes a new ballot per attempt).

**What the source says** (Charapko, Ailijiang, Demirbas, HotStorage 2019). The client asks a majority of followers
for their highest *accepted* slot, takes the highest, then asks any one replica whether that slot has been executed
("It is sufficient to check only a single follower for execution confirmation"); if not, it retries that check (the
"rinse" phase). If accepted and executed already match, one round suffices. PQR "does not change the write path on
Paxos" and "does not use leases". Without rinse their checker found non-linearizable reads; with it, none. Caveat:
"in some cases more rounds may be necessary if read conflicts with an ongoing write"; no bound is given (in their
runs no read needed more than two round trips).

**URL.** https://files.usenix.org/s3fs-public/cdn/hotstorage19-paper-charapko.pdf (reached by redirect from
https://usenix.org/system/files/hotstorage19-paper-charapko.pdf).

**How it could apply.** SNC's witness state is one register per machine (chosen value, open instance, promised and
accepted ballots). A read could ask a majority for (chosen version, whether an accept is outstanding in the open
instance). If a majority reports the same chosen version and nobody reports an outstanding accept, answer with it;
otherwise wait and re-ask (rinse), and only after a bounded number of tries fall back to the existing write round.
Nothing is persisted and no ballot is taken in the common case, so reads cannot bump writers' ballots.
Open points: (a) PQR is described for a leader-based multi-Paxos log; SNC's witnesses are leaderless
single-register Paxos per version, so the safety argument has to be redone for that shape (a value accepted by a
minority that the read quorum misses must not be "chosen" before the read returns without the read seeing it; this
is the classic reason a plain majority read is not enough). (b) An abandoned accept (proposer died) would make
reads wait forever unless something completes it; the fallback round handles that but is exactly today's behaviour.

**Label.** CONFIRMED for leader-based Paxos. HYPOTHESIS for SNC's leaderless per-version register; needs a model
check before any use.

**Read level.** READ(WF).

## Lead 6. Leases and clocks: what the published designs actually assume (AFR-R-29, AFR-R-09, AFR-D-01)

**SNC problem.** Standby read lease needs a stated drift bound; a fenced or cut-off primary serves stale reads.
D-01 (a) already selects term-scoped leases with a suspend-aware clock and a rate-drift bound `ρ`.

**What the sources say.**
- Raft (extended paper, section 8): a leader must "exchange heartbeat messages with a majority of the cluster before
  responding to read-only requests"; a lease instead "would rely on timing for safety (it assumes bounded clock
  skew)". Each new leader first commits a no-op.
- Paxos Made Live: "The master maintains a shorter timeout for the lease than the replicas - this protects the
  system against clock drift." While the lease is held, replicas "refuse to process Paxos messages from any other
  replica". A master **epoch number** is stored in the database and "all database operations are made conditional
  on the value of the epoch number", so a request is aborted if mastership was lost and regained in between.
- LeaseGuard (Davis et al., arXiv 2512.15659v2, MongoDB authors): "the log is the lease": the leader's lease is the
  age of its last committed entry; followers and elections are unchanged; a new leader may be elected before the old
  lease expires but cannot advance the commit index until the old leader's last entry is more than Δ old. It defines
  time as an interval `[earliest, latest]` and "older than Δ" as `t1.latest + Δ < t2.earliest`. With only local
  timers of known maximum drift ε, the write-deferral part is safe but "Inherited lease reads require correct clock
  bounds!" It cites stale-read bugs reported in HashiCorp Raft (2016) and etcd (2024) as open at the time of
  writing. It reports TiDB's lease causing about 10 s of unavailability after an election.
- CockroachDB leader leases, via a third-party review of the SIGMOD 2026 paper: stores grant each other "support"
  per epoch with an expiration over a peer-to-peer liveness layer; a leader with quorum support is "fortified";
  followers promise not to campaign or vote until a timestamp; sending the liveness heartbeat needs a disk write, so
  a store with a stalled disk loses its leases; leases rely on "the same 500ms max clock skew that CRDB assumes in
  general". The vendor blog confirms the liveness layer was verified in TLA+ and gives no clock details.
- Kleppmann: "You cannot fix this problem by inserting a check on the lock expiry just before writing back to
  storage"; the remedy is a monotonically increasing fencing token checked by the resource. Jepsen's etcd 3.4.3
  analysis reaches the same conclusion for etcd locks ("every interaction with the shared resource includes a
  monotonic fencing token") and reports violations even with healthy clocks.

**URLs.** https://www.cs.princeton.edu/courses/archive/spring22/cos418/papers/raft.pdf ;
https://www.andrew.cmu.edu/course/15-440/assets/READINGS/paxos-made-live.pdf ;
https://arxiv.org/html/2512.15659v2 (first 100,000 of 120,000 characters read) ;
https://emptysqua.re/blog/review-scalable-leader-leases-for-multi-consensus-groups-in-cockroachdb/ ;
https://cockroachlabs.com/blog/distributed-database-leader-leases ;
https://martin.kleppmann.com/2016/02/08/how-to-do-distributed-locking.html ;
https://jepsen.io/analyses/etcd-3.4.3

**How it could apply.**
1. For R-29's "needs a stated bound": every design above that states a bound states it as a configured constant
   (CockroachDB's 500 ms offset per the review; LeaseGuard's ε or an interval clock). None derives it. So the SNC
   contract can only be "safe if drift ≤ ρ, out of contract beyond", as AFR_001_SAFETY_ANALYSIS already has it; the
   useful additions are *detection* ideas: LeaseGuard's interval arithmetic is a clean way to write the wait rule,
   and it would let SNC use a bounded-error clock source later without changing the proof.
2. For R-09 (reads at a cut-off primary): the answer-time check D-01 requires is exactly the Kleppmann point. A
   check before execution is not enough; the authority check must be at answer time, and the lease the primary
   believes in must be shorter than what grantors honour (the Paxos Made Live asymmetry).
3. The CockroachDB detail "renewing support requires a disk write" is a direct, cheap answer to a gray failure SNC
   also has (a primary whose disk has stalled but whose network is fine keeps its lease): make lease renewal depend
   on a completed local fsync. I did not find this in SNC's docs (grep only).
4. Paxos Made Live's "epoch number in the database, every operation conditional on it" is the same as SNC's durable
   term fencing (R-12) and supports persisting the term before answering.

**Label.** CONFIRMED for each source's own system. HYPOTHESIS for items 1 and 3 as fits for SNC.

**Read level.** READ(WF); LeaseGuard PARTIAL (last 20,000 characters unread); the CockroachDB SIGMOD paper itself
was **not** read, only a review and the vendor blog, so its details are second-hand.

## Lead 7. Client-visible outcome classes: three published wordings (AFR-D-14, CORE_CONTRACTS H-2)

**What the sources say.**
- CockroachDB: "These errors are reported with the PostgreSQL error code `40003` (`statement_completion_unknown`)",
  message `result is ambiguous`; "ambiguity is only possible for the last statement of a transaction"; it is safe
  to retry only if the transaction is idempotent.
- FoundationDB developer guide: `commit_unknown_result` when "a client may be unable to determine whether a
  transaction succeeded"; the standard retry helper "treats this exception as retryable, so retry loops that don't
  check for commit_unknown_result could execute the transaction twice." The guide groups errors under "Errors where
  we know the State of the Transaction", "The commit_unknown_result Error" and "Non-Retryable Errors".
- FoundationDB "automatic idempotency" option: prevents `commit_unknown_result` "at a small performance cost", is
  marked "experimental and not recommended for use in production", and does **not** cover `transaction_timed_out`
  or `cluster_version_changed`, both of which can also mean an unknown commit.

**URLs.** https://docs.cockroachlabs.com/docs/stable/common-errors.md ;
https://apple.github.io/foundationdb/developer-guide.html ;
https://apple.github.io/foundationdb/_sources/automatic-idempotency.rst.txt

**How it could apply.** Both systems give "unknown" its own code, separate from "refused, no effect" and from
"retry", which is the versioned-category option in D-14. Two concrete cautions for SNC's taxonomy:
(1) FoundationDB's default retry loop silently retrying the unknown case is the exact failure CORE_CONTRACTS H-2
forbids ("the client library MUST NOT turn an in-doubt into OK"); (2) FoundationDB's caveat shows that a *timeout*
must be classified as in-doubt too, not as a failure, or the taxonomy leaks. SNC's `E_REPLAYED_OLD`, `E_FENCED`,
no-answer and expired-session cases would all map to the single in-doubt class.
I did not confirm at a source Jepsen's ok/fail/info model (the etcd report I read does not describe it):
UNVERIFIED RECALL that Jepsen records each operation as ok, fail (definitely did not happen) or info
(indeterminate), and treats info operations as possibly taking effect at any later time.

**Label.** CONFIRMED (both vendors document a distinct indeterminate status). HYPOTHESIS for the mapping.

**Read level.** READ(WF). Where FoundationDB stores idempotency ids and when it expires them: not found (the public
page does not say; the GitHub design folder could not be reached from this session).

## Lead 8. When dedup state is gone, published systems refuse; they do not guess (AFR-D-08 "refuse" option, CORE_CONTRACTS D-2, AFR-R-06)

**What the sources say.**
- Kafka KIP-98: producer id, epoch and first sequence are fields of each record batch, so dedup state is *inside
  the replicated data*; the broker keeps the per-partition map in memory and the cleaner "must preserve the range
  of sequence numbers that were ever used".
- Kafka KIP-360: when the broker has lost a producer's state (segment deletion, DeleteRecords, expiry) it answers
  `UNKNOWN_PRODUCER_ID`. The old client behaviour (reset the sequence to 0 and carry on in the same epoch) is called
  "fundamentally unsafe because it violates the uniqueness of produced records"; "we have no way to know whether the
  first attempt was successful or not". The fix is to bump the producer *epoch* through the coordinator; continuing
  after the error is allowed only "with the possibility of duplication or reordering".
- raft-dev thread (2020, no Raft author replied): participants quote the Raft dissertation section 6.3 as saying
  that allocating a new session for an unknown client "would risk duplicate execution"; a command with no session
  record is rejected with an error. One participant: "You can only guarantee linearizability within the context of a
  session."
- Xline (CNCF blog, 2024) implemented RIFL and reports that completion records were not yet persisted or migrated;
  after a leader change it can detect a duplicate but cannot return the earlier result; client-id expiry had to be
  delayed until related commands were synced.
- MIT 6.5840 sharded-KV lab text: the source group must "freeze" the shard, and FreezeShard/InstallShard/DeleteShard
  carry a configuration number; groups "must remember the largest Num they have seen for each shard." The page does
  not say what happens to duplicate-detection state on a move.

**URLs.** https://cwiki.apache.org/confluence/display/KAFKA/KIP-98+-+Exactly+Once+Delivery+and+Transactional+Messaging ;
https://cwiki.apache.org/confluence/spaces/KAFKA/pages/89068820/KIP-360+Improve+reliability+of+idempotent+transactional+producer ;
https://groups.google.com/g/raft-dev/c/Z9QGFD3Mryw ;
https://www.cncf.io/blog/2024/05/30/xline-command-deduplication-mechanism-ii-rifl-implementation/ ;
https://pdos.csail.mit.edu/6.824/labs/lab-shard1.html
Licences: no code read. Xline's licence not stated on the page read.

**How it could apply.** (i) Kafka's dedup state moves with a partition for free because it is in the batches; the
SNC analogue is lead 1(a): make the session record part of the slot's own data. (ii) KIP-360 is a published
record of the exact mistake SNC has today after `E_MOVED` and after TTL expiry ("session absent = new"), and of the
remedy shape: a server that cannot prove the session answers a distinct status, and the client gets a new identity
(epoch) only through an authority, which matches AFR-G-23 (server-issued or incarnation-qualified identity).
(iii) The Raft thread backs treating "unknown session" as an error class of its own in D-14.

**Label.** CONFIRMED for Kafka (KIP-360 states the unsafety and the fix). The Raft dissertation wording is
second-hand (quoted by a mailing-list participant; I could not open the dissertation text). HYPOTHESIS for SNC.

**Read level.** READ(WF) for the KIPs, the thread, the Xline post and the lab page.

## Lead 9. Witnesses that vote without data: MongoDB's documented arbiter hazards (AFR-D-03, AFR-D-11, AFR-G-12)

**What the source says** (MongoDB manual, "Replica Set Arbiter"). "Use a single arbiter to avoid problems with data
consistency. Multiple arbiters prevent the reliable use of the majority write concern." Warning: "If a secondary
node falls behind the primary, and the cluster is reconfigured, votes from multiple arbiters can elect the node that
had fallen behind. The new primary will not have the unreplicated writes even though the writes could have been
majority committed by the old configuration. The result is data loss." Since 5.3 multiple arbiters are refused
unless every node sets a flag. A primary-secondary-arbiter set loses `w: majority` availability when the secondary
is down.

**URL.** https://www.mongodb.com/docs/manual/core/replica-set-arbiter.md

**How it could apply.** SNC differs in a way that matters: its witnesses hold a decision record (in-sync state,
term) and refuse to promote a standby that was not in sync, where MongoDB arbiters hold nothing about data
progress. So the MongoDB data-loss case should not carry over as long as every promotion goes through that record.
The part that does carry over is the **reconfiguration** warning: the loss arises when membership changes while a
data node is behind. For D-11 this argues for the rule D-03 already sketches (membership change by compare-and-set
on the same record that holds the in-sync set and term), and for a test: change witness membership while the
standby lags, then kill the primary, and assert no promotion. The PSA availability note is the same trade-off as
SNC's `m = 2` default (G-12).

**Label.** CONFIRMED for MongoDB. HYPOTHESIS that SNC is exposed only through membership change.

**Read level.** READ(WF) (page returned nearly verbatim).

## Lead 10. etcd member replacement: remove, then add as a new member; removed identities are refused (AFR-D-11, AFR-D-13)

**What the source says** (etcd v3.5 "Runtime reconfiguration"). A failed member is replaced by removing it "and then
add a new member in its place"; "All changes to the cluster must be done sequentially." A removed member that is
started again from its old data directory exits on contact with an active member: "this member has been permanently
removed from the cluster. Exiting." A newly added member counts toward quorum "even if that member is not reachable"
so etcd, by default, "rejects reconfiguration requests if the number of started members will be less than a quorum."
Since v3.4 a member can be added as a non-voting learner and promoted "Only after its raft log has caught up".
The page does **not** state what a member restarted with a wiped data directory under its old identity does.

**URL.** https://etcd.io/docs/v3.5/op-guide/runtime-configuration/

**How it could apply.** Three rules for an SNC witness-replacement procedure: tombstone removed witness identities
so an old state file cannot rejoin (pairs with lead 2's UUID); admit a replacement first as non-voting (it learns,
answers READ, does not promise) and promote it by a second explicit step, which is also what section 7's
`recovering` state amounts to; refuse a membership change that would leave fewer live voters than a majority.

**Label.** CONFIRMED for etcd. HYPOTHESIS for SNC.

**Read level.** READ(WF). The claim in my brief, "disk wipe must rejoin as new member", was **not** found on this
page; KIP-853 (lead 2) is the source that states it outright.

## Lead 11. The intermittent failover failure (c4 in `test_port_auth_client`; missing second promotion): nothing found

I found no published postmortem that matches. What I can offer is only pointers already inside SNC's own docs plus
one inference, all unverified against the failing run:
- PAXOS_BALLOTS section 5 records that "a SIGSTOPped witness still accepts TCP connections, and on SIGCONT it
  serves the requests from its socket backlog late." If the failing case stops and resumes a process, a late-served
  request is a candidate cause. GUESS.
- PAXOS_BALLOTS section 4: after a clock step back, "the first PREPARE in each instance is refused once"; a single
  refused round with no retry inside the test's timeout would look like a promotion that never happened. GUESS.
- LeaseGuard and the CockroachDB review both describe election hold-off while an old lease or "support" promise is
  outstanding. If SNC's witness or standby honours a lease or `failover_ms` window from the first failover when the
  second kill happens, the second promotion would be delayed by design, and a tight test timeout would turn that
  into an intermittent failure. GUESS; REVIEW_QUEUE says the c4 cause is UNRESOLVED and the failed run's artifacts
  were not seen.

**Label.** UNRESOLVED. **Read level.** One search, no relevant source.

---

## Could not reach / only partly read

- **Raft dissertation (Ongaro), sections 6.3 and 6.4**: https://purl.stanford.edu/qr033xr6097 returned only a
  landing page. Session-expiry and lease-read statements attributed to it above are second-hand or from the
  extended paper.
- **FoundationDB idempotency design doc** on GitHub: `gh api` for apple/foundationdb answered 403 (repository access
  not enabled in this session). Where idempotency ids are stored and how they expire is not established.
- **CockroachDB SIGMOD 2026 paper** "Scalable Leader Leases for Multi-Consensus Groups": not read; only a
  third-party review and the vendor blog. Store-liveness persistence rules and restart handling not established.
- **LeaseGuard** (arXiv 2512.15659v2): last 20,000 of 120,000 characters unread.
- **KIP-853**: last 19,084 of 119,084 characters unread; release version not confirmed.
- **Protocol-Aware Recovery** (journal version): last 6,625 of 106,625 characters unread; the exact counterexample
  against mark-non-voting not extracted.
- **Not searched or fetched at all** (from the brief's starting list): Flexible Paxos, Cheap Paxos, Gray and
  Cheriton "Leases", Spanner TrueTime, TiKV witness RFC (one search, no usable hit), CockroachDB witness proposals,
  SQL Server witness, DRBD quorum, Pacemaker qdevice, Orleans, Restate (one search, not fetched), Styx, Redis
  Cluster slot migration (one search, not fetched), Hazelcast and Consul Jepsen reports, etcd ReadIndex docs,
  TiKV/CockroachDB range-move dedup. Nothing in this report should be read as covering them.
- **Jepsen ok/fail/info model**: not confirmed at a source (the etcd 3.4.3 report does not describe it).
- **Licences**: I read papers, wiki pages, docs and blog posts only; no source code was read, so no code licence was
  verified at a LICENSE file.
- **All quotes** came through WebFetch's extracting model and are not byte-verified.
- No page tried to direct me; nothing to report on that.
