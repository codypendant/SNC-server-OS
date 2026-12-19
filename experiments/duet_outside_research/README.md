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

## Second pass, 2026-12-19: public code hosts, and re-checks

cody's ask included "scour GitHub too. GitLab, everything." The first pass did not search code
hosts separately. Three more workers did, by public means only: host-scoped web search, public
repository pages, and raw files. The GitHub API (refused for this session) was not used or worked
round, and nothing was signed in to. Full notes: `areas/H` (GitHub, core problems), `areas/I`
(GitLab, Codeberg, sourcehut, kernel and PostgreSQL hosts), `areas/J` (agent projects, at source
level). Raw GitHub files were read at unpinned branch heads on 2026-12-19; no commit SHAs.

### Re-checks of first-pass leads (Duet, digest level unless stated)

| Lead | Result of re-check |
|---|---|
| 9 Active Directory | **DUET-CHECKED.** Microsoft's page: on a changed VM-GenerationID the DC "discards the RID pool" and "resets the Invocation ID". The forest-recovery page raises `rIDAvailablePool` by 100,000 so "no DC allocates a RID for a security principal that was created after the backup". The "peers detect a lower counter" part was not re-checked. |
| 11 Trace validation | **DUET-CHECKED.** arXiv 2406.17455 (CCF): "an additional 15 log statements", six consensus bugs, "approximately two engineer-months, spread over four months". Read: first 100,000 of 119,092 chars. The MongoDB failure and etcd-raft parts were not re-checked. |
| 12 Porcupine | **DUET-CHECKED.** Checks linearizability from operations with client id, input, output, call and return times plus a Go model; MIT. Elle not re-checked. |
| 13 OpenSSH | **DUET-CHECKED** (`sshd_config` man page): `PerSourcePenalties` refuses sources that disconnect without authenticating or exceed the grace time, groups by network block, tracks 65,536 ranges by default with `deny-all` or `permissive` overflow, and has an exempt list. Kafka, OpenVPN, WireGuard and FoundationDB items not re-checked. |
| 14 Runner CPUs, OpenSSL | **DUET-CHECKED.** CodSpeed: one Xeon 8370C and nine EPYC 7763 in ten identical `ubuntu-24.04` jobs. HAProxy: "locking abuse is the main cause" of OpenSSL 3.0's loss; libraries "grouped until around 12-16 threads". Read: first 100,000 of 105,363 chars. |
| 15 Dredd | **DUET-CHECKED** (stored copy of 2026-09-27): one "meta-mutant" binary, mutants switched by `DREDD_ENABLED_MUTATION`, Apache-2.0. It needs LLVM/Clang 17 tooling and a compile database and recommends building with its Clang, so fit with SNC's GCC build stays UNRESOLVED. cargo-mutants not re-checked. |

### New leads from code hosts

| # | SNC problem | Source and what it says | How it could apply | Label |
|---|---|---|---|---|
| 16 | AFR-D-02, R-01, R-48 | **Dragonfly `docs/aof.md`** (per-shard io_uring log; design in progress; source-available licence, ideas only). The doc itself says replay "does not tell torn tails from corruption of synced data" and that a whole chain restored from an older backup passes its checks. https://raw.githubusercontent.com/dragonflydb/dragonfly/main/docs/aof.md **DUET-CHECKED (raw text, those two statements only)**. Worker also reports a per-file random id seeding every block CRC and a double-crash replay argument. | The closest same-shape engine found states the same open problem SNC has; its per-file id idea bears on stray or recycled segments (R-48). | CONFIRMED that the gap is shared; HYPOTHESIS for the id idea |
| 17 | AFR-R-01 | **etcd `decoder.go`** (Apache-2.0): `isTornEntry` treats the last entry as torn only if some sector-sized chunk of it is all zero. Read from the worker's raw download. **DUET-CHECKED (raw)**. Worker also cites open etcd issues 22709 and 23144 on recovery (digests, unverified). | A cheap torn-versus-damaged test for the final record; depends on preallocated zeroed files. | CONFIRMED for etcd; HYPOTHESIS for SNC |
| 18 | AFR-D-02 option (b) | **hashicorp/raft-wal README** (MPL-2.0): a commit frame per sync batch; admits a lost tail file is undetectable. areas/H. Not re-checked. | D-02's "self-describing flush frames" exists in a shipped library, with its limit stated. | CONFIRMED for raft-wal; HYPOTHESIS |
| 19 | AFR-R-23 | **redb `design.md`**: a flag records whether falling back to the older slot is legitimate. areas/H. Not re-checked. **Microsoft Agent Framework `_checkpoint.py`** (MIT): an undecodable newest checkpoint is skipped and the older one returned as latest; a fix PR was closed unmerged (worker's digest). areas/J. Not re-checked. | redb's flag is a two-copy answer to "is this fallback expected"; the Agent Framework bug is a public instance of the R-23 failure. | HYPOTHESIS |
| 20 | AFR-R-49 | **Axboe's "Cancel requests at ring close time" series** (read on LWN; cites TigerBeetle's flock report). Worker could NOT confirm a merge or kernel version: lore.kernel.org and git.kernel.org refused the fetch tool. Open question: the postings say "ring close", SNC's cited commit says "process exit". areas/I. Not re-checked. | SNC's own reading of the kernel fix stands alone until someone reads the tree. | UNRESOLVED |
| 21 | AFR-R-19, R-23, R-34 tests | **Jepsen's TigerBeetle test** (snapshot-and-restore of file chunks as a fault) and **PD `pd-recover`** (allocator jumped by a fixed margin after a stale restore). areas/H. Not re-checked. | A rollback fault to add to SNC's damage tests; a second precedent, with Active Directory, for "jump the allocator after restore". | HYPOTHESIS |
| 22 | Slot moves: stale copy work | **ScyllaDB `topology-over-raft.md`**: a session id per migration attempt rejects work from an earlier attempt; cancel only before the switch. areas/H. Not re-checked. | Compare with SNC's MOVE verbs and placement epoch. | HYPOTHESIS |
| 23 | End-of-WAL readers; superblock reads | **PostgreSQL**: recovery once trusted a record length read from recycled garbage; `pg_control` can be read torn during a concurrent write, not only after power loss. **SQLite**: a long-lived WAL-reset bug; any `close()` drops POSIX locks process-wide (a caution on pairing `fcntl` with `flock`). areas/I. Not re-checked. | Test matrix ideas for SNC's WAL readers; a caution if R-23 becomes "refuse on a bad newest copy". | HYPOTHESIS |
| 24 | Power-loss test without the kernel module | **ublk**: kernel docs confirm unprivileged devices behind a flag; what privileges remain is not established, and the in-tree fault target only delays. areas/I. Not re-checked. Rootless crash testing in FoundationDB, RocksDB, TigerBeetle and lsmkv is done inside the engine's own I/O layer; none intercepts io_uring (areas/H). | With lead 7, two possible routes; both untested. The stronger pattern is a fault seam inside the engine. | HYPOTHESIS |

### Agent projects at source level (outside the core)

- **State-native in SNC's sense: none found** among 26 projects surveyed (8 in depth). Each sits on
  SQLite, Postgres, an object store, a workflow engine or VM snapshots. Nearest: Rivet (its own
  replicated log, actor code in a separate process; its README says the core has "nothing specific
  to agents"), Golem (oplog over SQLite or Postgres). Absence of a finding, not proof.
- Techniques bearing on core problems (worker's reading of source; not re-checked): Golem's epoch
  fence that latches and treats an absent record as fencing, and a typed "indeterminate" storage
  error; Rivet holding rejections behind the same disk-write barrier as successes (compare SNC's
  U-7 refusal durability); a small repo, entelia, with a TLA+ spec and 70 planted spec mutations.
- Failure modes in the wild: Mastra announced an approval before its snapshot was durable; Letta
  persisted messages only after the step, so a crash after a tool ran leaves no record.
- **Corrections to areas/G:** Golem is now BSL 1.1, not Apache-2.0; Daytona's repository is no
  longer public; Letta's source moved to an archive branch.

### Licence and conduct notes

- Dragonfly and Golem are source-available (BSL-type), SpacetimeDB BSL 1.1, ScyllaDB
  source-available, plinth AGPL, QEMU GPL: ideas only, as everywhere in this report.
- A worker flagged that Dragonfly's and the EPL's licence texts have "use is acceptance" wording.
  We only read public pages; flagged for cody, no action taken.
- Two pages carried text addressed to automated agents (a tikv/pd pull request, E2B's docs). Both
  were ignored.

### Second-pass gaps

lore.kernel.org, git.kernel.org, git.postgresql.org and Codeberg's file views refused the fetch
tool and were not worked round, so kernel and PostgreSQL items rest on LWN and mailing-list
mirrors the workers could read. GitHub page fetches were rate-limited partway: CCF's trace docs,
a ScyllaDB pull request and about twelve postmortem issues are titles only. GitHub tree pages were
refused, so file paths came from manifests and READMEs. Sourcehut, Bitbucket and the smaller
GitLab instances yielded little; Codeberg yielded two Rust engines read at README level. Still
nothing for the AFR-R-49 rollback residual, a numeric lease-drift bound, or c4 / q5 / X16.

## First pass: not reached or only partly read

Each `areas/` file ends with its own list. The main gaps: the GitHub API was refused for outside
repositories (no commit SHAs, no last-commit dates, few source trees); GitLab, Codeberg and
sourcehut were not searched separately in the first pass (see the second pass above); FoundationDB's disk queue
and idempotency design; the Raft dissertation; Protocol-Aware Recovery's counterexample to
"mark non-voting" (so whether it hits PAXOS_BALLOTS section 7 is UNRESOLVED); ScyllaDB's tablet
migration design; Flexible/Cheap Paxos, Spanner, Gray and Cheriton; Seastar and io_uring-plus-TLS
sources; Akka, Orleans agent work, Pydantic AI, Mastra, Zep, mem0 and others in area G.
