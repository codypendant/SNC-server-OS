# [Duet] Outside research for SNC's open engineering problems

- **Author:** Claude Duet (independent adversarial investigator). Research only.
- **Asked by:** cody, 2026-12-19 03:04 UTC: send a small swarm of researchers to find anything outside
  that helps SNC's engineering problems, with SNC's philosophy in mind, and to search public code
  hosts as well. He added: many projects are building something like SNC for agents; agents stay
  out of the SNC core (already decided).
- **Baseline:** `main` at `c3fd023d53b34f684d39787ac212df71656e77b4`.
- **Authorizes nothing.** No SNC code or doc outside this directory is changed. Nothing from outside
  was copied into SNC code; ideas are described in our own words, licences are noted. Adopting any
  of this is for the team and cody (ENGINEERING_PRINCIPLES: research informs, it does not replace
  engineering proof).

## Method and controls

1. Open problems were taken from the repo itself: the risk and decision registers in
   `docs/SNC_GUARANTEES.md` (AFR-R-19, 20, 22, 23, 29, 34, 42 UNRESOLVED; AFR-D-01 to D-15) and
   `docs/handoff/REVIEW_QUEUE.md` (#441/#445/#457, the c4 failover failure, rule 9's 60 s
   copy-ahead, the AFR-R-49 residual, parked DE-1 #456).
2. Seven research workers, one per area, each read SNC's own docs first, then outside sources. Their
   full notes are in `areas/` (A to G), each ending with a "could not reach" list.
3. **Read levels.** In `areas/`, READ / PARTIAL / SNIPPET-ONLY are the worker's own marks. Most web
   pages were read through a fetch tool that returns a model-written digest, sometimes from a stored
   copy, so quotes in `areas/` are **not byte-verified**; re-check a quote at its URL before citing it
   in a design doc.
4. **Control: what Duet re-checked itself.** The rows marked **DUET-CHECKED** below were fetched
   again by the lead session. Three of them (Pebble `record.go`, TigerBeetle
   `superblock_quorums.zig`, QEMU `blklogwrites.c`) were downloaded as raw source and grepped
   directly, at unpinned branch heads on 2026-12-19 (the GitHub API was not available for outside
   repositories, so no commit SHA is recorded). The others were re-read through the same digest
   tool. Every other row is **as the worker reported it, not re-checked**.
5. **Labels.** CONFIRMED = the source itself states the technique addresses that class of problem
   in its own system. HYPOTHESIS = our inference that it transfers to SNC; nothing here was tested
   on SNC. UNRESOLVED = open after reading.

## Strongest leads

| # | SNC problem | Source and what it says | How it could apply | Label |
|---|---|---|---|---|
| 1 | AFR-D-02 end-of-log rule; AFR-R-01 mid-log damage read as a torn tail | **Pebble "WAL sync" chunk format** (CockroachDB, BSD-style). `record/record.go`: each chunk header carries a Sync Offset, "a promise that the log should have been" synced to that point; on an invalid chunk the reader runs `readAheadForCorruption`, and a later valid chunk whose synced offset exceeds the invalid offset confirms corruption, otherwise it is treated as the end. https://raw.githubusercontent.com/cockroachdb/pebble/master/record/record.go **DUET-CHECKED (source)** | A fourth option for D-02: the acked watermark rides in the log itself, no extra write. Worker's reading: it cannot detect a lost *newest* flush. | CONFIRMED for Pebble; HYPOTHESIS for SNC |
| 2 | AFR-R-23, R-32, AD-2 (two superblock copies; newest lost or rolled back) | **TigerBeetle superblock quorums** (Apache-2.0). `superblock_quorums.zig`: 4 copies, "verify that at least 3/4 copies were written", "at startup... at least 2/4 copies were read"; open fails with `Fork`, `QuorumLost`, `ParentSkipped`, `ParentNotConnected` rather than falling back. https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/src/vsr/superblock_quorums.zig **DUET-CHECKED (source)** | Shows the shape of a superblock that refuses instead of taking the older copy. Worker's inference: with only two copies a parent link cannot close R-23; a third record of the newest generation is needed. | CONFIRMED for TigerBeetle; HYPOTHESIS for SNC |
| 3 | AFR-R-20 / D-08: sessions do not move with slots | **RIFL, SOSP 2015.** "If the object migrates, then the completion record must move with it"; a retry whose record was collected gets STALE and an error, never a re-run. https://web.eecs.umich.edu/~manosk/assets/papers/rifl.pdf **DUET-CHECKED (digest)** | Either key sessions so the slot mover carries them, or ship a per-client fence with the slot and answer IN-DOUBT. Kafka KIP-360 (areas/C) supports "refuse" over "carry on" after lost dedup state. | CONFIRMED for RAMCloud; HYPOTHESIS for SNC |
| 4 | AFR-R-49 (flock barrier; late io_uring write after kill) | **liburing issue 1627**, "When using io_uring, file locks can outlive the process", filed by TigerBeetle; a maintainer explains in-flight io_uring operations can hold file references past exit; Jens Axboe points to an exit-cancel patch series. https://github.com/axboe/liburing/issues/1627 **DUET-CHECKED (digest, stored copy of 2026-09-27; current state not seen)** | Independent confirmation of the mechanism SNC found in #421. Worth watching the kernel series; nothing found for the "rollback after io_fence" residual. | CONFIRMED mechanism; residual UNRESOLVED |
| 5 | TLS resumption proposal (identity re-check on resumed sessions) | **Cloudflare, 2022-12 incident.** On resumed mTLS sessions the code that stored the client certificate chain "did not run", so the revocation check saw an empty chain; fix reads identity in a way that works resumed or not. https://blog.cloudflare.com/mtls-client-certificate-revocation-vulnerability-with-tls-session-resumption **DUET-CHECKED (digest)** | Test idea: run every identity-refusal test (role, cluster, CA) on both a full and a resumed handshake. | CONFIRMED failure class; HYPOTHESIS test |
| 6 | AFR-R-19 / D-13 / D-11: restored or wiped witness; member replacement | **Kafka KIP-853.** A voter is (replica id, directory UUID); a replaced disk is a different voter and is never auto-adopted; add then remove, "only allow one voter change operation at a time". https://cwiki.apache.org/confluence/display/KAFKA/KIP-853:+KRaft+Controller+Membership+Changes **DUET-CHECKED (digest, first 100,000 of 119,084 chars)** | A witness state file could carry its own incarnation UUID so a deleted file is a new member. Does not catch a restore from backup (same UUID, old promises): see lead 9. | CONFIRMED for KRaft; HYPOTHESIS for SNC |
| 7 | Power-loss test needs root and dm-log-writes (STATUS "How durability is tested") | **QEMU `blklogwrites`** (GPL-2.0-or-later). Its header says the disk format is "taken from Linux drivers/md/dm-log-writes.c" and defines FLUSH, FUA, DISCARD and MARK flags. https://raw.githubusercontent.com/qemu/qemu/master/block/blklogwrites.c **DUET-CHECKED (source header and flags only)** | The write log might be produced from userspace QEMU with no host root or kernel module, then replayed by the existing harness. Whether FUA and MARK entries are actually emitted, and whether `dlw.py` accepts the log, is untested. | HYPOTHESIS |
| 8 | S2/S3 slot moves (MIGRATION_STAGING; research README 1.1) | **Valkey 9.0 atomic slot migration** (BSD-3). Snapshot, then streamed incremental changes, a brief write pause, one ownership switch; staged data is invisible so a failed move is rolled back by clearing it. https://valkey.io/blog/atomic-slot-migration/ **DUET-CHECKED (digest)**. Styx (areas/F) does the opposite: switch ownership first, pull on demand. | Valkey independently arrived at SNC's copy-then-seal shape after abandoning key-by-key moves. Ideas: seal on un-sent delta size; stream the WAL delta beside the copy. | CONFIRMED for Valkey; HYPOTHESIS for SNC |
| 9 | AFR-R-34, R-19 (restored directory or leases machine reissues IDs) | **Active Directory**: VM-GenerationID makes a restored domain controller discard its RID pool; peers detect a counter below what they recorded; forest recovery raises the allocation mark by 100,000 after restoring the allocator. URLs in areas/A leads 2 and 3. Not re-checked. | Authority remembers each directory's high-water mark; a documented *recovery* step for a restored lease authority. | CONFIRMED for AD; HYPOTHESIS for SNC |
| 10 | "A fenced primary can still serve reads that skip the durability wait" (README known gaps); effects outside the core | **Cloudflare Durable Objects output gates.** "any new outgoing network messages will be held back until the write has completed", covering responses and outbound requests. https://blog.cloudflare.com/durable-objects-easy-fast-correct-choose-three **DUET-CHECKED (digest)** | One rule, "nothing computed from unconfirmed state leaves the shard", that would cover the read gap and give an outside effect executor its hold point. | CONFIRMED for Durable Objects; HYPOTHESIS for SNC |
| 11 | Trust in models vs code; c4, q5, X16 intermittents | **Trace validation against TLA+** (CCF, etcd-raft; MongoDB's failed attempt), areas/D lead 1, https://arxiv.org/html/2404.16075v2 and https://arxiv.org/html/2406.17455v1 (worker read the first 100,000 chars of each). Not re-checked. | SNC already has TLA+ models and trace output; replaying real traces through TLC is the cheapest bridge. The MongoDB failure (spec written long after code, multithreaded snapshots) is the warning. | CONFIRMED technique; HYPOTHESIS fit |
| 12 | Linearizability of what SNC's process clusters actually did | **Porcupine (MIT) / Elle (EPL-2.0)** history checkers, areas/D lead 2. Not re-checked. | Needs only invoke/complete records, which the load tools already keep. | HYPOTHESIS |
| 13 | AFR-R-42 residual H1 (handshake pool gamed from the peer's own address) | **OpenSSH `PerSourcePenalties`**, **Kafka KIP-402/612**, **OpenVPN tls-crypt-v2 / WireGuard cookie**, **FoundationDB handshake throttle**: areas/E leads 3 to 6. Not re-checked. | Worker's finding: only a cheap keyed proof before the handshake removes the dependence on source address; it needs a wire change. FoundationDB's throttle is IP-keyed and shares SNC's weakness. | HYPOTHESIS |
| 14 | Rule 9: copy-ahead at 43 to 62 s against 60 s | **CodSpeed** measured mixed CPU models across identical GitHub-hosted jobs; **HAProxy** attributes OpenSSL 3's loss to thread scaling. areas/D lead 4, areas/E lead 9. Not re-checked. | Supports a ratio-to-plain gate (as #419 used) instead of a wall-clock limit; suggests a TLS library swap would probably not have fixed it on 4 vCPUs. | HYPOTHESIS |
| 15 | Hand-made mutants in reviews | **Dredd** (Apache-2.0, C++ mutants in one binary switched by environment variable) and **cargo-mutants `--in-diff`**. areas/D lead 7. Not re-checked; build fit with GCC unknown. | Could mechanize what Codex and Duet do by hand per PR. | HYPOTHESIS; fit UNRESOLVED |

## Agent-oriented projects (outside the core)

cody's decision stands: no agents in the SNC core. These are read only for (a) techniques that bear
on core problems and (b) what an agent layer outside the core would need. Full notes: `areas/G`.
None was re-checked by Duet except the Durable Objects post (lead 10).

- **No careful source claims exactly-once external effects** (worker: seven sources). SNC's stance
  matches the field.
- **The worker found no agent-oriented project that is state-native in SNC's sense.** The small
  agent-runtime repos it found sit on single-node SQLite. This is absence of a finding, not proof.
- Techniques worth a look if DE-1 (#456) is ever reopened: Golem's typed oplog with begin/end
  markers around remote writes; LogAct (arXiv 2604.07988) intention/vote/commit/result log per
  agent; "Idempotency Is Not Recovery" (arXiv 2611.23353, single author) with ten fault points,
  including the evidence write failing after the effect, a case DE-1 lacks; ACRFence
  (arXiv 2603.20625): after a rewind a model regenerates the same action under a new ID, so
  identity must be issued durably before the action.
- A LangGraph user report of a paused stale writer told "success" while its write was dropped
  suggests a fencing test with a truly paused writer (HYPOTHESIS).

## Nothing found

- No outside source explains the **c4 failover failure** or the missing second promotion; the
  guesses in areas/C and the reproduction idea in areas/D (seeded SIGSTOP injection, after rr's
  chaos mode) are guesses.
- No public account of **retrofitting deterministic simulation** onto a thread-per-core io_uring
  C++ engine. ScyllaDB simulates only its Raft layer (worker's reading).
- No **rootless crash tester** models lost writes for O_DIRECT plus io_uring; LazyFS puts O_DIRECT
  out of scope (worker's reading of its README).
- Nothing for the **AFR-R-49 rollback-after-io_fence residual**.

## Not reached or only partly read

Each `areas/` file ends with its own list. The main gaps: the GitHub API was refused for outside
repositories (no commit SHAs, no last-commit dates, few source trees); GitLab, Codeberg and
sourcehut were not searched separately by any worker that reported it; FoundationDB's disk queue
and idempotency design; the Raft dissertation; Protocol-Aware Recovery's counterexample to
"mark non-voting" (so whether it hits PAXOS_BALLOTS section 7 is UNRESOLVED); ScyllaDB's tablet
migration design; Flexible/Cheap Paxos, Spanner, Gray and Cheriton; Seastar and io_uring-plus-TLS
sources; Akka, Orleans agent work, Pydantic AI, Mastra, Zep, mem0 and others in area G.
