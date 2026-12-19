# H. GitHub: projects and in-repo design documents that bear on SNC's core problems

- **Worker:** research worker H (code hosts: GitHub only). Research only; nothing in SNC was changed.
- **Date of all fetches:** 2026-12-19 (UTC). First-pass files read first: `experiments/duet_outside_research/README.md`
  and the URL lists of `areas/A..G` (sources already there are not repeated, except where a new file of the
  same project was read).

## Method, controls and limits (read this before citing anything)

1. **Two ways of reading, with different trust.**
   - **RAW**: the file was downloaded with `curl` from `raw.githubusercontent.com` and read or grepped directly.
     Text is exact as of the branch head on 2026-12-19. **No commit SHA is recorded** (the GitHub API was not
     used, as instructed), so branch heads are unpinned, except one file fetched at a SHA that a search result
     gave (Jepsen TigerBeetle `checker.clj`, downloaded but not analysed).
   - **DIGEST**: the page (issue, PR, docs site) was read through the fetch tool, which returns a model-written
     summary, in several cases from a **stored copy** (date given per source). Quotes from DIGEST sources are
     **not byte-verified**. Re-check at the URL before citing in a design doc.
2. **How raw URLs were formed.** Search results gave `github.com/<owner>/<repo>/blob/<branch>/<path>` or a repo
   root. I read the same file at `raw.githubusercontent.com/<owner>/<repo>/<branch>/<path>`. For repo roots I
   tried `README.md` and `LICENSE` on `main` and `master`. A few in-repo paths were taken from a README's own
   links (lsmkv `docs/design.md`, ravel `docs/known-limitations.md`, `docs/porting.md`). Seven paths came from
   my recall and were confirmed only by the download succeeding (HTTP 200): TigerBeetle
   `src/testing/storage.zig`, FoundationDB `fdbrpc/include/fdbrpc/AsyncFileNonDurable.h`, RAMCloud
   `src/UnackedRpcResults.h`, ScyllaDB `docs/dev/topology-over-raft.md`, redb `docs/design.md`, RocksDB
   `db/log_format.h` and `db/log_reader.cc`. Two recalled paths returned 404 and are listed at the end.
3. **Activity** (stars, last commit) is given only where a page showed it. Raw files show none, so for most
   repositories activity is **not known**. I say so per lead.
4. **Licences** are from the LICENSE file I downloaded, or from a file header, or marked "not fetched".
5. **Two licences contain "access or use is acceptance" wording.** Dragonfly's `LICENSE.md` (DSAL) says "By
   accessing or using the Software, you agree to this Agreement", and its definition of Software includes
   Documentation. Jepsen's TigerBeetle tests are EPL-2.0, whose preamble says any use, reproduction or
   distribution is acceptance. I read public files only, clicked nothing and accepted nothing; I note it so the
   owner can decide whether anyone should read further in those two repositories. Nothing was copied.
6. **No code copied.** Designs are described in my own words. Short quoted phrases are for identification.
7. **Pages that address automated readers.** The tikv/pd PR #11515 page contains review-bot blocks addressed
   to automated agents (per the digest). I treated them as page content and did nothing they asked. No other
   page tried to direct me.
8. **Labels.** CONFIRMED = the source states it for its own system. HYPOTHESIS = my inference for SNC, untested.
   UNRESOLVED = open after reading. Read level: READ / PARTIAL / SNIPPET-ONLY.
9. **SNC facts used below** were checked in the read-only clone at the time of writing: the risk register rows
   in `docs/SNC_GUARANTEES.md`; `src/core/storage.cpp` uses `fallocate` for WAL segments and spare segments
   (lines 848, 1087); a grep of the tree for "recycl" outside this research directory returned nothing, so I
   state "SNC does not recycle WAL segments" as **what the grep showed**, not as a design statement.

---

## Leads examined at the file level

### H1. Dragonfly "Sharded AOF" design document (same shape as SNC: per-shard log on io_uring, checkpoints, replay)

- **URL (RAW):** https://raw.githubusercontent.com/dragonflydb/dragonfly/main/docs/aof.md (1,130 lines; I read
  Part 1 whole and, in Part 2, On-Disk Format, Writer, Checkpoint flow and crash safety, Global-command
  barrier, End of log, Resuming the log, Corruption Scenarios Not Covered, Re-base, Testing, Open Questions.
  I/O Mode, Time-based commands, Fsync policy and Atomic groups were **not** read.) **PARTIAL (about 70%).**
- **Tracking issue (DIGEST, stored copy 2026-10-01):** https://github.com/dragonflydb/dragonfly/issues/8404,
  "AOF MVP: per-shard log, checkpoints and replay", open, opened 2026-09-28 by romange, 0 of 10 sub-issues
  done at that copy. So this is a **design in progress, not shipped code** as far as I saw.
- **Licence:** Dragonfly Source-Available License (`LICENSE.md`, RAW). Source-available, not open source; see
  Method 5.
- **SNC problems:** AFR-D-02 (end-of-log rule), AFR-R-01 (mid-log damage read as torn tail), AFR-R-03 (LSN reuse),
  AFR-R-46/47/48 (trusting segment names and listings), AFR-R-34 and R-19 by analogy (a chain restored from an
  older backup), checkpoint contract CC-1..5.
- **What the source says (CONFIRMED for the design document, in my words):**
  1. *Per-file random id seeds the block checksum.* Each segment header carries a random id chosen when the
     file is prepared, and that id is the first input to every block's CRC. A block therefore validates only in
     the file it was written to. Blocks also carry their first LSN and a record count, and consecutive blocks
     must satisfy `next.first_lsn == prev.first_lsn + prev.n_records`.
  2. *Spare segments are published by link, never by replacing.* A spare is created under a temporary name,
     its header written and synced, then hard-linked to the final name ("never replacing an existing
     segment"), the temporary name removed, and the directory synced. The stated result: a final name only
     ever points at a file whose header is durable, and no directory sync sits on the write path.
  3. *Writes are issued in parallel at fixed offsets, so a crashed tail can contain holes followed by valid
     blocks.* Replay keeps the longest valid prefix and discards everything after the first invalid block,
     "including valid blocks after a hole and later segments".
  4. *Cleanup after a discard is itself made crash-safe and retryable:* the segment is truncated and synced;
     later segments are renamed to a `.discarded` suffix from highest sequence to lowest, with a directory
     sync after each rename, so an interrupted cleanup leaves the remaining files contiguous.
  5. *"The files must describe exactly the state replay produced, or a second crash replays them
     differently."* The worked case: a cross-shard command present in one shard's log but torn off another's
     is applied everywhere on replay; if the shorter log is then simply continued, a second crash replays the
     new writes first and the old cross-shard command afterwards, erasing them. Their answer is a forced
     checkpoint before serving.
  6. *It states its own gap plainly.* Section "Corruption Scenarios Not Covered": replay "uses the same rule
     for torn tails and for corruption of synced data"; damage in the middle discards the rest; and "A whole
     chain restored from an older backup of the same node passes." Listed possible later additions: "a
     durable-offset record in the segment header, so damage before it is reported as corruption instead of
     truncated", fixed framing so replay can skip a damaged frame, a strict load mode and a check tool.
  7. *Error policy:* a failed write or sync stops that shard's log and is never retried, citing the 2018
     PostgreSQL fsync finding; only a later checkpoint cut after the failure clears it.
  8. *An open edge case they list:* an external tool replacing the base file between load and manifest
     commit, with the question whether the manifest should record the file's identity (inode, size, checksum).
- **How it could apply (HYPOTHESIS):**
  - Item 1 is a cheap answer to two SNC rows at once: a stray or renamed file under a live segment's canonical
     name (AFR-R-48) and stale content if SNC ever reuses segment files would both fail the checksum instead of
     being parsed. It needs a WAL format change, so it belongs with AFR-D-02/D-06, not before.
  - Item 2 could replace rename-into-place for SNC's spare segments if any path can today overwrite an
     existing name. **UNRESOLVED:** I did not trace how SNC publishes spares beyond seeing `fallocate` plus
     `fsync` at `storage.cpp:1087-1091`.
  - Item 5 is a test idea that costs nothing in design: **double-crash tests**. Crash, recover, write, crash
     again at each step of recovery's own clean-up, then check that the second recovery reads the same history
     the first one served. H2's etcd issue #22709 is a real instance of exactly this class.
  - Item 6 is independent confirmation that a serious same-shape engine currently has SNC's AFR-R-01 as a
     *documented non-goal* and names the same fix direction as D-02 option (a), a durable offset. It is not
     evidence that the gap is acceptable for SNC, whose AFR-G-14 forbids it.
- **Activity:** issue opened 2026-09-28 (stored copy); nothing newer seen.

### H2. etcd WAL: the sector-zero torn-write test, and two open issues about recovery after a crash

- **URLs:** RAW https://raw.githubusercontent.com/etcd-io/etcd/main/server/storage/wal/decoder.go (231 lines,
  **READ** lines 95-200); DIGEST (stored copy 2026-11-10) https://github.com/etcd-io/etcd/issues/22709;
  DIGEST (live) https://github.com/etcd-io/etcd/issues/23144.
- **Licence:** Apache-2.0 (`LICENSE`, RAW).
- **SNC problems:** AFR-D-02, AFR-R-01, AFR-G-14(b) (what may be called a torn tail), and the double-crash class.
- **What the source says:**
  - *Decoder (CONFIRMED, RAW).* When a record fails to parse or its CRC does not match, the decoder asks
    whether it is a torn entry. The test applies **only when one file remains to be read** (the last segment).
    It cuts the record's bytes at 512-byte sector boundaries of the file and declares "torn" if **any** whole
    sector chunk is all zero. Torn gives an unexpected-EOF error (repairable); otherwise a CRC error (fatal).
    The record length is also checked against the remaining file size before any allocation.
  - *Issue #22709 (DIGEST).* Open, opened 2026-11-06 by shubham3-ucb, no labels, no maintainer reply at the
    stored copy; found "by reading the code while building a formal model", **not reproduced on hardware** by
    the author. Claim: on open for writing, the WAL zeroes everything after the last valid record, but that
    zeroing is not synced; after a second crash the old residue can reappear behind newly appended records, and
    because it no longer chains, the decoder reports a CRC mismatch, which the server does not repair, so the
    member cannot start. Suggested fix: sync after the zeroing. Linked PR #22712 (open).
  - *Issue #23144 (DIGEST).* Open, opened 2026-12-15 by marios-50, no maintainer reply seen. Claim, with the
    author's own reproduction on a three-member cluster using a device-mapper fault script: after a **failed**
    WAL sync the process exits and is restarted without a reboot; Linux leaves the failed pages in the page
    cache marked clean; recovery reads the WAL **through the page cache**, treats the never-persisted entry as
    durable and appends after it; a later reboot shows a zero hole, the decoder calls it end-of-log and the
    zero-to-end step erases acknowledged records behind it. Author's reported result: 0 of 20 acknowledged
    writes survived in 5 of 5 runs with one member down. I did not verify any of it.
- **How it could apply (HYPOTHESIS):**
  - The sector-zero test is a *heuristic* for telling a torn tail from damage with no format change: damage
    in the last record that left no all-zero sector is called corruption and fails closed. It only works where
    unwritten space reads as zero, which SNC's `fallocate`d segments give. It **cannot** tell a torn tail from
    a lost flush that left zeros, and it misreads bit rot that happens to zero a sector as "torn". So it
    narrows AFR-R-01, it does not close AFR-D-02.
  - #23144 asks a question of SNC rather than answering one: **does recovery ever read WAL bytes through the
    page cache that an earlier failed write could have left there?** SNC's writer uses `O_DIRECT` (per
    AFR-R-49's row). **UNRESOLVED:** I did not check whether SNC's recovery reader opens segments with
    `O_DIRECT`; a grep for `O_DIRECT` near recovery code in `src/` found nothing, which proves neither answer.
    If recovery reads buffered, a test that fails one WAL write, restarts without reboot, then drops caches
    would settle it.
  - #22709 is the concrete double-crash example for H1 item 5: any byte recovery *changes* (zeroing,
    truncating, renaming) must be durable before the first new append is acknowledged.

### H3. hashicorp/raft-wal README: a commit frame per sync batch, and a written table of storage assumptions

- **URL (RAW):** https://raw.githubusercontent.com/hashicorp/raft-wal/main/README.md (746 lines; **READ** lines
  1-66 and 175-460: limitations, frames, crash safety, head and tail truncation, system assumptions, the
  section on the Protocol-Aware Recovery paper; the per-system comparison sections for SQLite, etcd, LMDB,
  BoltDB, RocksDB at 459-705 were **not** read).
- **Licence:** MPL-2.0 (`LICENSE`, RAW). The search result's page title called the repository "experimental
  raft storage". Activity not known.
- **SNC problems:** AFR-D-02 option (b) "self-describing flush frames"; AFR-R-03; AFR-R-48; G-14.
- **What the source says (CONFIRMED, RAW):**
  - Every append batch ends with a **commit frame** holding a CRC over all bytes written since the previous
    commit frame, written just before the single sync. Recovery of the tail segment walks frames remembering
    the last two commit frames: a tail that ends in a non-commit or bad frame is cut back to the last commit
    frame, and a final commit frame whose CRC fails is cut back to the one before. Their argument: nothing is
    written after a commit frame until its sync returns, so the previous commit frame is always acknowledged.
  - They assume sector writes are **not** atomic but do assume "powersafe overwrite" (appending into a
    partly-filled sector never damages the bytes already there), and they say outright that they do not
    checksum on every read and treat silent latent damage as the filesystem's job.
  - A stated limitation that matches SNC's worry exactly: if the tail segment file is **lost after entries
    were committed to it**, the log "can't distinguish that from a crash during rotation", because metadata is
    not updated on every append. They accept this.
  - Tail truncation: every segment gets a **unique id separate from its base index**, so a file left over from
    a truncated-away tail can never be mistaken for its replacement with the same base index; truncated
    segments are never reused.
  - They decline the Protocol-Aware Recovery format and say that paper's design "seems to make stronger
    assumptions about sector atomicity than we are comfortable with".
- **How it could apply (HYPOTHESIS):** this is D-02 option (b) in a shipping library, with its limits written
  down by its authors. It shows (b) alone does **not** detect a lost newest flush or a lost tail file, which is
  the residual the first pass also found for Pebble. For SNC the useful pieces are the unique segment id
  (again, as in H1) and the discipline of publishing a one-page "what we assume about the disk" table next to
  the format; SNC's AFR-G-14 text could cite such a table. The README is also a ready reading list for the
  assumptions of five other stores (sections not read).

### H4. RocksDB: three things in one repository

**(a) An in-process "lose what was not synced" file system for tests.**
- **URL (RAW):** https://raw.githubusercontent.com/facebook/rocksdb/main/utilities/fault_injection_fs.h (1,238
  lines; **PARTIAL**: header comment, the class comment at 462-535, the option setters, a grep of method names).
- **Licence:** dual GPLv2 / Apache-2.0 per the file header.
- **What it says (CONFIRMED, RAW):** a wrapper file system that tracks, per file, what has been written since
  the last sync. Its stated purpose: "simulate data loss upon system crash by only having process crashes".
  It offers dropping all unsynced data, dropping a random part of it, and deleting files created since the
  last directory sync, plus injected read, write and metadata errors with a binary log of what was injected.
  A comment admits an older mode returned only synced data to readers of open files, which is not what a
  real file system does, and marks that mode deprecated.
- **SNC problem:** the README's "Nothing found: no rootless crash tester models lost writes for O_DIRECT plus
  io_uring". **HYPOTHESIS:** the route every engine I read took (RocksDB here, FoundationDB in H5,
  TigerBeetle in H6, lsmkv in H9) is **not** an external fault file system but a seam *inside* the engine's
  own I/O layer. For SNC that would be a test backend behind the WAL writer that records each write and each
  durability point and, on a simulated crash, materialises a directory holding only what was durable, plus
  optionally a random subset of what was not. It needs no root and is indifferent to O_DIRECT. Its weakness
  is the one RocksDB's comment shows: the model is the test author's belief about the disk, and can be wrong
  in either direction. It complements the dm-log-writes run, it does not replace it.

**(b) Recycled WAL files and a "predecessor" record.**
- **URLs (RAW):** https://raw.githubusercontent.com/facebook/rocksdb/main/db/log_format.h (**READ**, 60 lines of
  content) and https://raw.githubusercontent.com/facebook/rocksdb/main/db/log_reader.cc (**PARTIAL**: lines
  318-340, 360-400, 575-625 and a grep).
- **What it says (CONFIRMED, RAW):** records in a recyclable log carry the 32-bit log number in the header; the
  reader drops any record whose log number is not the file's as an "old record". With recycling on and the
  tolerant recovery mode, a bad checksum in a recycled file ends reading quietly instead of reporting
  corruption, because old bytes are expected there. Separately there is a record type "for WAL verification"
  in which a log file records its **predecessor's** log number and last sequence number; the reader compares
  that with what it actually saw in the previous file and reports a mismatch as corruption.
- **How it could apply (HYPOTHESIS):** the predecessor record is a small, local chain check that fits SNC's
  AFR-R-46/47/48 family: each new segment states which segment came before it and where that one ended, so a
  missing, swapped or shortened *older* segment is detected from the log itself, not from file names. It
  does not help the newest segment (nothing points back at it yet), which is the same residual again.

**(c) An open issue showing how recycling plus tolerant recovery loses a whole session.**
- **URL (DIGEST, live):** https://github.com/meta/rocksdb/issues/15914 (the search result gave this owner
  path). Open, opened 2026-12-05 by hanke580, no maintainer reply; a second user reported reproducing it on
  `main`. Claim: with log recycling on, a recycled log that received no new records still holds old-use
  records; a later open reads it first, sees a stale record, the point-in-time mode stops there without
  error, the next (real) log is dropped because its first sequence number is not the expected one, and the
  check that should fail the open is skipped when there are no table files. The open returns OK and
  previous-session synced writes are gone.
- **SNC lesson (HYPOTHESIS):** a caution, not a technique. "Tolerate a bad tail" and "reuse files that contain
  old valid-looking bytes" interact badly, and the failure is silent. If SNC ever considers recycling
  segments for speed, H1's per-file checksum seed is the defence, and "recovery returned OK" must never be the
  test oracle; acknowledged-write presence must be.
- **Related, SNIPPET-ONLY (search-result titles, pages not read):** facebook/rocksdb PR #15458 "Don't recycle a
  WAL until its old writer is closed"; facebook/rocksdb issue #15422 "RepairDB with recycle_log_file_num > 0
  replays the recycled (already flushed) WAL"; facebook/rocksdb PR #6351 "Disable recycle_log_file_num when it
  is incompatible with recovery mode"; scylladb/scylladb PR #32353 "commitlog: write a recycled O_DSYNC
  segment with the overwrite alignment" (the title alone suggests an O_DSYNC alignment difference between
  appending and overwriting; the fetch was rate-limited twice, so that reading is a **guess from the title**).

### H5. FoundationDB `AsyncFileNonDurable`: the simulator's model of a file that loses power

- **URL (RAW):** https://raw.githubusercontent.com/apple/foundationdb/main/fdbrpc/include/fdbrpc/AsyncFileNonDurable.h
  (about 650 lines; **PARTIAL**: comments only, by grep).
- **Licence:** not fetched by me (the first pass records FoundationDB sources; I did not re-download LICENSE).
- **What it says (CONFIRMED, RAW comments):** a wrapper around a real async file that "will randomly destroy
  sectors that it is writing when killed", to simulate power failure. Each write is delayed a random time or
  until a sync or kill. On a kill, per page, the wrapper chooses among writing correctly, corrupting, or not
  writing; comments give the odds (a non-durable write is correct with probability one third; within a
  corrupted write a sector is skipped one time in four; half of bad writes get garbage). Truncates may or may
  not happen. Before a file's first sync it lives under a temporary name and is renamed on sync, and
  "by not calling sync, we simulate a failure to fsync the directory". Writes are durable on a kill one time
  in ten.
- **SNC problem and application (HYPOTHESIS):** same as H4(a), with two details worth taking: (1) the fault
  model includes **garbage**, not only zeros or old bytes, which is what makes "torn tail versus damage"
  tests honest; (2) the directory-entry loss is modelled by a rename trick, a cheap way to test SNC's
  AFR-R-46 style listing assumptions without a real power cut.

### H6. TigerBeetle `src/testing/storage.zig`: faults limited to what the cluster is supposed to survive

- **URL (RAW):** https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/src/testing/storage.zig
  (**PARTIAL**: header comment, options block, the reset-on-crash function, a grep). The first pass read the
  superblock and journal files of this project, not this one.
- **Licence:** Apache-2.0 (LICENSE fetched by the first pass, not by me).
- **What it says (CONFIRMED, RAW):** an in-memory disk with read and write latency, sector corruption on
  read or write, **misdirected writes** (a write landing at the wrong offset, modelled by overlays so it can
  be undone), and on crash, corruption of a sector targeted by each in-flight write with a set probability.
  The header states the rule that makes the fuzzer's failures meaningful: it "injects faults that a
  fully-connected cluster can (i.e. should be able to) recover from"; a cluster-wide "fault atlas" spreads
  faulty areas across replicas so at least one replica keeps a good copy; with one replica, the log "can only
  be corrupted by a crash, never a read/write".
- **How it could apply (HYPOTHESIS):** the idea to copy is the *atlas*, not the code: when SNC injects disk
  damage in a two-node group plus witnesses, generate the damage from one plan that guarantees the
  configuration's own contract still promises recovery, so that every failure is a bug and never "the test
  broke more than the contract covers". SNC's fault model document already draws that line in prose.

### H7. ScyllaDB `docs/dev/topology-over-raft.md`: tablet migration stages, cancellation, and "topology guards"

- **URL (RAW):** https://raw.githubusercontent.com/scylladb/scylladb/master/docs/dev/topology-over-raft.md
  (about 1,330 lines; **PARTIAL**: Tablet transitions 325-372, Cancelling 443-466, Strongly-consistent tablets
  588-727, Topology guards 946-1012). The first pass listed "ScyllaDB's tablet migration design" as not
  reached.
- **Licence:** ScyllaDB Source Available (LICENSE recorded by the first pass; not re-fetched).
- **SNC problems:** S2/S3 slot moves and MIGRATION_STAGING; AFR-G-37/G-38 (migration serving proof, epoch
  adoption); the class "a failed move leaves something running".
- **What the source says (CONFIRMED, RAW):**
  - Migration is a fixed sequence of stages committed to the cluster's consensus group, each with a written
    **precondition** (for example: before streaming, every write that succeeds reaches both the old and new
    replica sets; before cleanup, no write can reach a replica outside the new set).
  - **Cancellation is only allowed up to and including the copy stage**, "where writes still go to the
    leaving replica so rolling back loses nothing"; later stages only roll forward.
  - **Topology guards.** Their motivating failure, in nine steps: a migration fails but leaves behind an
    asynchronous copy task; the migration is retried and completes; a later delete is applied and its
    tombstone collected; then the stale copy task delivers the old value and resurrects the key. The cure:
    each stage of each migration gets a unique **session id** stored in the consensus state; every operation
    with side effects carries it as a permit and must turn the permit into a live guard before each
    side-effecting section, which fails once the session is closed; moving to the next stage closes the
    session and runs a barrier that (1) makes every node see the closure and (2) waits for all guards under
    closed sessions to be released. "Stale RPCs which carry the permit of an already closed session will be
    rejected after the barrier".
  - For the consensus-replicated tablets, correctness is "argued with two facts, never with 'the barrier
    ran'": a *drained* fact (nothing with a view older than stage S runs or can start on host h) and a
    *synced* fact, with a table of the only four steps that put an invariant at risk and the drain each one
    needs. A design note says a replica must derive its local state "from its current tablet map, on every
    update and at boot, never from having seen a particular stage", because a lagging replica sees only the
    newest of several changes.
  - It also documents a small accepted anomaly ("A demoted replica can lead for one commit").
- **How it could apply (HYPOTHESIS):**
  - The session-id permit is a direct candidate for SNC's slot mover: give each move attempt (not each slot,
    each *attempt*) an id recorded where the placement epoch lives, carry it on every copy and seal message,
    and have the destination refuse any message whose attempt is closed. That is one mechanism against a
    late copy batch from an abandoned attempt landing after a retried move or after the slot moved again.
    Whether SNC already has an equivalent in its epoch checks is **UNRESOLVED**: I did not read
    MIGRATION_STAGING for this.
  - "Cancel only before the ownership switch; after it, only roll forward" matches Valkey's design from the
    first pass and gives SNC an explicit rule to write into the move state machine.
  - "Derive from the current map at boot, never from having seen a stage" is a review rule for SNC's
    recovery of a half-finished move.

### H8. redb `docs/design.md`: two commit slots and a flag that says whether falling back is legitimate

- **URL (RAW):** https://raw.githubusercontent.com/cberner/redb/master/docs/design.md (**PARTIAL**: super-header
  88-104, commit strategies 339-386, media assumptions 705-730).
- **Licence:** MIT (`LICENSE-MIT`, RAW; whether a second licence file exists was not checked).
- **SNC problems:** AFR-R-23 (silent fallback to the older superblock copy), AFR-R-32, AFR-G-02.
- **What the source says (CONFIRMED, RAW):** the file header holds two commit slots, each with its own
  checksum, and one control byte whose bits say which slot is primary, whether recovery is required, and
  whether the primary was written with **two-phase commit**. In the default one-sync mode the primary is
  flipped in the same sync as the data, so on open the primary must be verified (newer transaction id, all
  checksums good) and, if that fails, the store "will replace the partially updated primary with the
  secondary". In two-phase mode (data synced first, then the flip synced) the flag marks the primary as
  "guaranteed to be valid, and repair won't look at the secondary slot". Assumptions listed: single-byte
  writes are atomic, sync makes writes durable, powersafe overwrite.
- **How it could apply (HYPOTHESIS):** redb's default is exactly the behaviour SNC's AFR-R-23 calls a defect,
  which is fine for a single-file embedded store and not for a superblock that holds `next_lease`. The useful
  idea is the **flag**: record durably, apart from the copies, whether the newest copy was confirmed durable.
  If it was, a bad newest copy is damage and the node must refuse (R-23's desired outcome); if not, falling
  back is a legitimate torn update. With only two copies this needs the confirmation mark to live somewhere
  that survives the loss of the newest copy, which is the same "third record" the first pass inferred from
  TigerBeetle. **UNRESOLVED** whether SNC's lease reservation could tolerate the extra sync on that path.

### H9. brv52/lsmkv: O_DIRECT store whose crash test replays a recorded operation trace to every crash point

- **URLs (RAW):** https://raw.githubusercontent.com/brv52/lsmkv/main/README.md (**READ**) and
  https://raw.githubusercontent.com/brv52/lsmkv/main/docs/design.md (**PARTIAL**: lines 245-305).
- **Licence:** **no LICENSE file found** at `main/LICENSE` or `master/LICENSE` (HTTP 404), so treat as all
  rights reserved until shown otherwise. Small personal repository; activity not known. Its README says its
  io_uring backend "has not yet been compiled or tested in the development environment".
- **SNC problem:** rootless power-loss testing with O_DIRECT (STATUS "How durability is tested").
- **What the source says (CONFIRMED, RAW):** a preload library records every create, write, truncate, extend,
  sync, rename and unlink under the data directory, with acknowledgement marks interleaved. For each crash
  point k the harness builds the directory two ways: **prefix** (all operations before k applied) and
  **durable** (only operations made durable by a later sync before k: data needs a sync of the same file, a
  name change needs a sync of the directory), then runs recovery on each and checks two invariants (every
  acknowledged write present with the right value; nothing present that was never written). Reported on the
  author's machine: 496 operations, 130 crash points, 260 recoveries, 0 failures, and the harness is
  mutation-tested (acknowledging without the sync gives 44 violations in the durable model). Two limits they
  state: the trace mode "forces the pread backend because io_uring submissions bypass libc", and durability
  barriers "always go through libc, never" the io_uring sync operation, so the shim can see them; and the
  model covers only the two extremes that the ALICE paper calls prefix and sync-only.
- **How it could apply (HYPOTHESIS):** this is the cheapest rootless design I found that is honest about
  io_uring: it does not intercept io_uring at all, it requires a **synchronous fallback write path used only
  under test**. SNC already has a `pwritev2` fallback (mentioned in `docs/AFR_001_DURABILITY_DECISIONS.md`
  line 424), so a trace-and-materialise harness could run on that path. What it cannot test is anything
  specific to the io_uring path, including AFR-R-49. Because there is no licence, take the idea only.

### H10. b00tkitism/plinth: a small Rust engine of nearly SNC's shape, with a deterministic simulator

- **URL (RAW):** https://raw.githubusercontent.com/b00tkitism/plinth/main/README.md (283 lines; **PARTIAL**:
  lines 1-140 read, the rest grepped). **README only**; no source file read. The repository page fetch was
  rate-limited, so stars and last-commit date are **not known**.
- **Licence:** GNU AGPL-3.0 (`LICENSE`, RAW). Reading is fine; **any code reuse would bind SNC to AGPL**, so
  ideas only.
- **What the README claims (CONFIRMED only as the README's own claims; nothing verified):** one
  single-threaded loop per core on io_uring with nothing shared; 16,384 virtual shards, each in a Raft group
  of three; two durability modes (sync before every acknowledgement, or acknowledge from memory on two
  replicas and sync every 10 ms); live shard moves between groups coordinated through etcd; an "outbox" for
  items sent between groups where "each stream is ordered, deduplicated and acknowledged, and survives
  crashes, failover and moves"; an applied-change feed in which "Writes that a power loss takes back are
  reported to the reader, never served as if they stood"; and "A deterministic simulator that runs whole
  clusters in one process, with fake disks that can lose power, crash points at every durable step, network
  faults and shard moves", replayable from a seed. It states about 1,300 tests and 1,600 simulator seeds.
- **SNC problems:** the README's "Nothing found: no public account of deterministic simulation on a
  thread-per-core io_uring engine"; AFR-R-20 (dedup across moves); cross-shard obligations (G-07, G-09).
- **How it could apply (HYPOTHESIS):** this is the closest *shape* match found in this pass, and it was built
  with simulation from the start in Rust, which is the SNC Rust implementation's position, not the C++
  one's. Two things are worth a file-level read by someone who accepts AGPL reading: how the outbox keeps
  dedup state across a shard move (SNC's D-08), and how "crash points at every durable step" are enumerated.
  **UNRESOLVED**: maturity, author track record and whether the claims hold; a README is not evidence.

### H11. FelixMiddelhoff/ravel: deterministic simulation library for C++20, with a disk model

- **URLs (RAW):** https://raw.githubusercontent.com/FelixMiddelhoff/ravel/master/README.md (**PARTIAL**, lines
  1-150) and https://raw.githubusercontent.com/FelixMiddelhoff/ravel/master/docs/known-limitations.md
  (**READ** to line 80). `docs/porting.md` was downloaded but not read.
- **Licence:** MIT (`LICENSE`, RAW, "Copyright (c) 2026 ravel contributors").
- **What it says (CONFIRMED as its own statements):** version 0.4.0, "has not been used outside this
  repository yet". Seeded scheduler over C++20 coroutines, virtual time, lossy channels, and disks where "a
  write is visible at once but only durable after sync, and a crash loses, tears or keeps each unsynced
  write"; a failing seed replays exactly and a shrinker reduces the recorded choice list. Its limitations
  page is candid: all tests were written by the author; the disk model "has not been checked against real
  hardware or a real filesystem"; tasks are cooperative on one thread, so "a race that needs preemption
  inside a plain function is not found", and "Real threads inside the code under test make runs
  unrepeatable"; no clock drift between nodes.
- **SNC problem:** retrofitting simulation onto the C++ engine; c4/q5/X16 intermittents.
- **How it could apply (HYPOTHESIS):** it does **not** fit SNC's C++ engine as it stands, by its own
  limits: SNC runs real per-core threads and real io_uring, and ravel needs all concurrency expressed as its
  coroutines. It could fit an isolated protocol core (the Paxos ballot logic, the lease arithmetic) if that
  logic can be compiled without threads or sockets. The recorded-choice shrinker is the idea most worth
  borrowing for SNC's own seeded SIGSTOP injector proposed in the first pass. Too young to depend on.

### H12. etcd-io/raft `tla/README.md`: what trace validation needs from the implementation, and its two known limits

- **URL (RAW):** https://raw.githubusercontent.com/etcd-io/raft/main/tla/README.md (**READ**, about 110 lines).
  The first pass read the papers; this is the in-repo operating guide.
- **Licence:** not fetched for this repository.
- **What it says (CONFIRMED, RAW):** trace points are compiled in only under a build tag; the application
  supplies a logger object; the trace specification reads newline-delimited JSON, one event per line; "To
  preserve the causality of events across nodes, run all application instances on the same machine and store
  traces in the same file"; sampling must be off. Known issues listed by the authors: (1) the specification
  assumes state is persisted atomically, but a real crash can persist a prefix, so they plan a
  non-deterministic validation mode; (2) validating about 3,000 trace events takes minutes and grows
  non-linearly, so they validate in batches.
- **How it could apply (HYPOTHESIS):** two concrete requirements for SNC's own attempt: one totally ordered
  trace file per cluster run (SNC's process clusters on one host can do that), and a specification that
  allows **partial persistence on crash** from day one, since SNC's interest is precisely crash recovery.
  The batch-size limit says to validate short scenario traces, not soak runs.
- **microsoft/CCF: SNIPPET-ONLY.** Search results show PR #8706 "Docs: add Formal Verification and Trace
  Validation page", PR #8849 "Simplify and speed up consensus trace replay with MessagePack captures" and
  PR #8576 on tracing vote responses; none of the pages could be read (rate limit), and my recalled path
  `tla/README.md` returned 404. So I can confirm only that CCF's trace validation is under active change in
  2026 by title. CCF's licence is Apache-2.0 (`LICENSE`, RAW).

### H13. Jepsen's TigerBeetle test suite: a nemesis that snapshots and restores chunks of a file

- **URL (RAW):** https://raw.githubusercontent.com/jepsen-io/tigerbeetle/main/README.md (**READ**, lines 18-60
  closely). `checker.clj` at a SHA from the search result was downloaded, **not read**.
- **Licence:** EPL-2.0 (`LICENSE`, RAW). See Method 5.
- **What it says (CONFIRMED, RAW):** the suite has a nemesis option named for snapshotting file chunks,
  combined with kill, that can be aimed at named zones of the data file (superblock, WAL, client replies,
  grid). Under "Known Limitations" it says snapshot-and-restore faults against the superblock can make
  TigerBeetle 0.16.27 "panic on every startup", "thanks to the WAL containing valid entries which appear to
  be ahead of the superblock's timestamp", and that this fault is left out of the default run. It also says
  "Helical faults in the WAL can permanently disable a TB cluster", so those are off by default too. A
  workload called `idempotence` resubmits the same ids and checks that two creates never both succeed.
- **SNC problems:** AFR-R-23 (superblock rollback), AFR-R-19 (witness state restored), AFR-R-34 (restored
  directory reissues ids), AFR-R-05/G-21 (dedup).
- **How it could apply (HYPOTHESIS):** a **rollback nemesis** is the missing test for three of SNC's
  UNRESOLVED rows and needs no root: stop the process, copy aside a chosen region or file (superblock copy,
  witness state file, lease file), let the system run on, later stop it and write the old bytes back, start
  it. The oracle is "refuses with a named error, or serves without reissuing or regressing", never "starts".
  The TigerBeetle result is a caution that even a four-copy superblock design reached a crash loop under this
  fault, i.e. detected-but-unavailable, which is the safe side.

---

## Leads read at issue, PR or docs level only

### H14. centrifugal/centrifuge PR #644: "fail instead of losing" for an idempotent operation during a slot move

- **URL (DIGEST, live):** https://github.com/centrifugal/centrifuge/pull/644. Merged 2026-09-25, author FZambia.
  Licence not fetched.
- **What it says (per the digest):** an idempotent publish stores its result under a key in the same cluster
  slot. During a Redis Cluster slot migration the call was redirected to the importing node, ran there,
  recorded "done", and reported success, but the subscribers were still on the old node, so nothing was
  delivered and the retry was then suppressed by the stored result. The fix makes the importing node answer
  "try again" before the script runs, so "the publish fails and can be retried"; a test simulates a migrating
  slot.
- **SNC problem:** AFR-R-20 / AFR-G-26 / AFR-D-08. **Label:** CONFIRMED for that project (as digested);
  HYPOTHESIS for SNC. It is a third independent project (after RIFL and Kafka in the first pass) choosing
  "refuse and let the client retry after the move" over "carry on", and its bug shows the failure can be a
  **false success**, not only a duplicate: the dedup record moved ahead of the effect. SNC's D-08
  recommendation (refuse as IN-DOUBT) matches.

### H15. pingcap/docs `pd-recover.md`: the allocator is advanced by a fixed safe margin when recovering from a possibly stale copy

- **URL (RAW):** https://raw.githubusercontent.com/pingcap/docs/master/pd-recover.md (**PARTIAL**: Method 1
  whole, Method 2 through "Get allocated ID").
- **Licence:** CC BY-SA 3.0 (`LICENSE`, RAW, first lines).
- **What it says (CONFIRMED, RAW):** when a majority of the placement servers is lost and service is rebuilt
  from one survivor, "the node might contain outdated data. If the alloc_id and tso data roll back, the
  cluster data might be corrupted or unavailable." The recovery tool therefore raises the stored allocation
  id "by a safe value of 100000000". It does **not** touch the timestamp allocator; the operator must make
  sure the local clock is later than the failure time. For a full rebuild, the operator must supply an
  allocation id "larger than the currently largest allocated ID value", found from the last leader's metrics
  or logs.
- **SNC problem:** AFR-R-34, AFR-G-02 (leases never issued twice after a restore). **HYPOTHESIS:** same shape
  as the Active Directory lead in the first pass, from an open-source system: restore of the id authority is
  an *operator procedure with a mandatory jump*, not something the authority can detect alone. For SNC's
  128-bit ids a large jump costs nothing. The weak point is visible in their own text: the jump size is a
  constant believed to exceed anything issued since the copy, and the "find the largest id from logs" step is
  manual. A related PR, https://github.com/tikv/pd/pull/11515 (DIGEST, merged 2026-11-25), had an earlier
  title mentioning "prevent ID rollback" per the search result, but the digest of the merged page describes
  only request-count validation and batching; I found **no** rollback detection in it.

### H16. databendlabs/openraft `docs/protocol/read.md`: lease reads, and a counterexample about reads that outlive leadership

- **URL (RAW):** https://raw.githubusercontent.com/databendlabs/openraft/main/openraft/src/docs/protocol/read.md
  (**PARTIAL**: lines 13-70 and 161-222).
- **Licence:** Apache-2.0 (`LICENSE-APACHE`, RAW; a second licence may exist, not checked).
- **What it says (CONFIRMED, RAW):** the lease read policy's guarantee is "slightly weaker" because "it assumes
  that clock drift between nodes is bounded"; **no numeric bound is given** in the part I read. Two details
  are more useful than the drift sentence: (1) "A follower that restarts honors its leader's lease for a full
  lease period after the restart: until then, it neither votes for another candidate nor campaigns"; (2) a
  seven-step schedule showing that a read authorised by a leader, paused, and resumed after that node stepped
  down can return a newer value than a later read on the new leader, with the conclusion "Routing requests
  only to leaders is therefore insufficient".
- **SNC problems:** AFR-R-29 (lease depends on drift), AFR-D-01 section 14.1, AFR-R-09/R-14, AFR-G-28.
  **HYPOTHESIS:** (1) is a rule SNC's authority model should state for witnesses and standbys: a restarted
  voter that cannot remember when it last granted must wait out one full lease before granting again, or
  the lease is void across restarts. (2) is a ready-made linearizability test schedule for SNC's standby
  read lease: authorise a read, stall the thread (SIGSTOP), fail over, resume. The drift bound itself remains
  **UNRESOLVED**; nothing found on GitHub states and defends a number.

### H17. tikv/tikv issue #12876: witness replicas that keep the log but not the data

- **URL (DIGEST, stored copy 2026-09-27):** https://github.com/tikv/tikv/issues/12876. The digest could not show
  state, date or author. A participant is quoted saying the work is "paused"; the RFC and user documentation
  were still open items in the checklist.
- **What it says (per the digest):** two full replicas plus a witness that stores the replicated log but
  never applies it, votes, takes leadership only at low priority and is moved off it, refuses reads and
  writes, skips log trimming while a peer lags, and is promoted to a full voter by the placement service
  when a peer is down or far behind.
- **SNC problem:** AFR-D-03 (pairs with witnesses) and AFR-D-13. **HYPOTHESIS:** this is a different kind of
  witness from SNC's (SNC's witnesses are Paxos acceptors for the failover decision and hold no log). The one
  transferable rule is "a witness must not let the log be trimmed past what a lagging full replica still
  needs". No correctness analysis was on the page, and the work appears unfinished, so weight it lightly.

### H18. Garnet developer docs: slot migration

- **URL (DIGEST, live):** https://microsoft.github.io/garnet/docs/dev/cluster/slot-migration (project docs site,
  generated from the microsoft/garnet repository). Licence not fetched.
- **What it says (per the digest):** the source marks the slot as migrating, which blocks writes and still
  allows reads; keys are scanned and sent in batches; ownership is handed over by bumping the source's
  configuration epoch. Each client session takes the current epoch before processing a request; after a
  local configuration change the changing thread waits until every active thread has moved to the next
  epoch, so later commands see the new slot state. The page says writes through the redirect option have "no
  consistency guarantees", and it does **not** describe failure handling, rollback, duplicates or sessions.
- **SNC relevance (HYPOTHESIS):** the per-thread epoch wait is the same idea as SNC's per-shard epoch
  adoption (G-38) and as Scylla's "drained" fact in H7; Garnet gives no proof and no failure story, so it adds
  confirmation of the pattern only. Garnet blocks writes for the **whole** copy, which SNC's copy-then-seal
  avoids.

### H19. RAMCloud `src/UnackedRpcResults.h`: the code side of RIFL

- **URL (RAW):** https://raw.githubusercontent.com/PlatformLab/RAMCloud/master/src/UnackedRpcResults.h
  (**PARTIAL**: class and member comments only). Licence: ISC (`LICENSE`, RAW).
- **What it says (CONFIRMED, RAW comments):** each master keeps a per-client table of results of linearizable
  requests not yet acknowledged by the client; a cleaner removes clients whose lease expired, a limited
  number per pass; a protector object can pin one client's records past lease expiry for transaction
  recovery; and the cleaner consults the tablet manager "to check whether the master owns any tablet with
  NOT_READY state", so it does not collect a client's results while a tablet is still arriving.
- **SNC problem:** AFR-R-20 / D-08, AFR-R-06 (session expiry). **HYPOTHESIS:** the last point is a rule the
  paper does not spell out and SNC would need if it ever moves sessions with slots: **session garbage
  collection must be paused on a node while any slot it is receiving is not yet ready**, or an expired-looking
  session is collected just before its records arrive. I did not read the migration code that moves the
  records.

### H20. Same-shape projects seen only by README or title

- **apache/iggy** (RAW README, grep only; https://raw.githubusercontent.com/apache/iggy/master/README.md;
  Apache-2.0 per its README badge). Its README states a "thread-per-core shared nothing architecture" with
  `io_uring` and the `compio` runtime. It is a message log, not an object store. **SNIPPET-ONLY** beyond those
  lines; no design document was located. The first pass also mentions it.
- **PierreZ/moonpool** (README and Apache-2.0 LICENSE downloaded, **not read**) and **adityakamble03/ledger**
  ("C++ with a checksummed WAL, crash recovery and deterministic simulation testing", README downloaded,
  **not read**, no LICENSE file found): candidates only.
- **Small Rust repositories from one search, titles only, nothing fetched** (so no claim about them):
  kevincaicedo/infinitydb, kennthhz/cascade-db, developer-yasir/velocitydb, akram6t/blinkdb,
  IgorOffline/celeriant-db-main, jc19000/cannes ("Thread-per-core actor engine for Rust"),
  Ciago-Technologies/elitesand ("actor state, durable mutation logs").

---

## Postmortem-style issues found by search but not read (titles only; SNIPPET-ONLY)

These came back from targeted searches. I could not open them (GitHub page fetches were rate-limited by the
fetch service). The titles are quoted so the team can judge; **I make no claim about their content**.

| Repository and issue | Title as the search result showed it | SNC row it might bear on |
|---|---|---|
| NervaLog/nerva #246 | "Jepsen LazyFS: writes on O_DSYNC fds are lost by lose-unfsynced-writes" | rootless testers: suggests LazyFS may treat O_DSYNC writes as unsynced (guess from title) |
| ratchet-relay/ratchet-server #138 | "A node restored from an older copy of its data is not detected, and a cluster cannot be restored from backups" | AFR-R-19, R-34 |
| kodflow/forgejo-raft #65 | (French) a restored DATA_DIR returns under the same id and incarnation, an acknowledged write is lost and the old leader stays divergent and Ready | AFR-R-19, R-34 |
| joyautomation/nautilus #976 | "quorum: two controllers with unreadable state files can grant a term below one already led (fencing-token regression)" | AFR-R-19, R-23, G-04 |
| gluster/glusterfs #1266 | "Got 'split-brain' while having an arbiter" | AFR-D-03 |
| deventlab/d-engine #505 | "Deterministic simulation testing: lease reads under per-node clocks" | AFR-R-29 |
| etcd-io/raft #166 | "Question about LeaseRead" | AFR-R-29 |
| rstmdb/rstmdb #19 | "Writes are acknowledged after the open WAL segment is deleted or replaced, and are lost on restart" | AFR-R-48 |
| IceFireDB/IceFireDB #1082; nutsdb/nutsdb #697 | acknowledged writes lost: missing directory sync; failed sync with offset not rewound | G-14, R-46 |
| GreptimeTeam/greptimedb #9712 | "Raft Engine WAL periodic sync never fsyncs, so sync_period has no effect" | test oracle: a durability knob that silently does nothing |
| tursodatabase/turso #8593 | "WAL recovery treats a short read of the WAL header as an empty WAL, silently discarding committed data" | AFR-R-46 (same class SNC already fixed) |
| nats-io/nats-server #7564 | read by DIGEST (stored copy 2026-09-27); already covered through the Jepsen report in areas/B lead 7; maintainers call the lazy sync "by design" | none new |

A pattern, stated as an **observation about the search results, not a finding**: many of these 2026 issues in
small repositories have long, precise, similarly structured titles. Some may be machine-written reports. That
does not make them wrong, but none should be cited without reading and reproducing.

---

## Cross-cutting observations (all HYPOTHESIS unless marked)

1. **Nobody found here solves "lost newest flush" locally.** Dragonfly's design (H1), raft-wal (H3), lsmkv
   (H9) and RocksDB's predecessor record (H4b) each say or imply that the newest file's tail cannot be
   distinguished from loss without a record held somewhere else. Three of them say so in writing. This agrees
   with the first pass and is **CONFIRMED as those authors' statements**; for SNC it means AFR-D-02 needs
   either the separate watermark or the replica, and the format tricks only shrink the window.
2. **A per-file random id mixed into every record checksum** appears independently in Dragonfly's design (H1)
   and as a unique segment id in raft-wal (H3); RocksDB uses the log number for the same purpose (H4b). It
   addresses stray, renamed, recycled and truncated-then-replaced files in one move.
3. **Recovery's own writes are a crash surface.** etcd #22709 (H2), Dragonfly's ordered `.discarded` renames
   and second-crash argument (H1), RocksDB #15914 (H4c). A double-crash test matrix is cheap and I saw no sign
   in this pass that SNC has one (**UNRESOLVED**: I did not survey SNC's tests for it).
4. **Rootless power-loss testing is done inside the engine everywhere I looked** (H4a, H5, H6, H9, H10, H11),
   by a test I/O backend that knows what was synced. No repository found intercepts io_uring from outside;
   lsmkv says explicitly that it cannot and switches backend under test.
5. **Rollback as a first-class fault** exists in Jepsen's TigerBeetle suite (H13) and as an operator procedure
   in PD (H15). Nothing found *detects* a rolled-back directory by itself without a second party remembering
   a high-water mark.
6. **Move attempts need their own identity** (H7 sessions), separate from the slot's epoch, to reject late
   messages from an abandoned attempt.

## Nothing found

- **AFR-R-49 residual** (rollback after `io_fence`; late io_uring write after kill): searches for io_uring with
  SIGKILL and late writes, and for flock with io_uring, returned only unrelated issues (list below). Nothing
  beyond liburing #1627 from the first pass.
- **A stated, defended numeric clock-drift bound for lease reads**: none.
- **A witness or arbiter postmortem that matches SNC's Paxos-acceptor witness with restored state**: only the
  unread titles in the table above.
- **An in-memory object or actor store that executes objects in place per core with its own WAL** and
  publishes design documents: none read. plinth (H10) is the nearest by its README and is a keyed engine
  framework on Raft; the "actor" repositories were seen by title only.
- **The c4 failover failure, q5, X16**: nothing bearing on them.

## Could not reach / only partly read

**Blocked or failed**
- GitHub HTML pages through the fetch tool were **rate-limited by the fetch service** (its message says the
  limit is the service's shared cap, not a refusal by GitHub) from about two thirds of the way through. Failed
  twice and abandoned: https://github.com/scylladb/scylladb/pull/32353. Failed once, never retried:
  https://github.com/b00tkitism/plinth (repository page), https://github.com/microsoft/CCF/pull/8706.
- 404 on recalled raw paths: `microsoft/CCF/main/tla/README.md`;
  `apple/foundationdb/main/fdbrpc/include/fdbrpc/AsyncFileNonDurable.actor.h` (the `.h` path worked).
- 404 on LICENSE for brv52/lsmkv and adityakamble03/ledger (both branches tried); 404 on
  FelixMiddelhoff/ravel `main` (its branch is `master`).
- The `gh` CLI and api.github.com were not used, as instructed. Consequence: no commit SHAs, no last-commit
  dates, no star counts, no directory listings.

**Partly read** (details in each lead): Dragonfly `aof.md` about 70%; raft-wal README about half;
`fault_injection_fs.h`, `log_reader.cc`, `AsyncFileNonDurable.h`, `storage.zig`, `UnackedRpcResults.h` by
comments and grep, not line by line; Scylla topology document four sections of about twenty; redb design
three sections; openraft read document two sections; `pd-recover.md` first half; plinth README first half.
All DIGEST sources are model summaries, several from stored copies dated 2026-09-27 to 2026-11-10.

**Downloaded but not read:** Dragonfly `docs/rdbsave.md`; ravel `docs/porting.md`; Jepsen TigerBeetle
`checker.clj`; PierreZ/moonpool README; adityakamble03/ledger README.

**In scope but not attempted for lack of budget:** Dragonfly `df-share-nothing.md` and its slot-migration
code; Garnet's checkpoint and AOF developer pages; Redpanda design notes; glommio- and monoio-based stores;
seastar-based small projects; madsim, turmoil, shuttle and loom repositories beyond what the first pass has;
jepsen-io/redpanda and jepsen-io/redis test repositories (found by search, not opened); TiKV raft-engine log
recycling; CockroachDB RFCs on leader leases and store identity; LogCabin client sessions; flaky-test
reproduction tools. GitLab, Codeberg and sourcehut were outside this worker's scope.

**Searches that returned nothing useful** (all restricted to github.com)
- "io_uring SIGKILL write completes after process exit pending writes land late issue WAL restart": ten
  results, none about a write landing after process death.
- "flock io_uring lock still held after process killed data directory lock ...": five results, all unrelated
  (liburing #390 and fio #1432 are EAGAIN reports).
- "witness arbiter replica split brain restored witness state lost promise two primaries issue postmortem":
  only the unread small-repository titles listed above and the already-covered drudge/sable #529.
- "refuse to start data directory restored from older backup rollback detection generation OR incarnation
  ...": only small-repository issues (two listed above); no established project.
- "lease read clock drift bound leader lease design doc raft stale read issue": openraft's document (H16)
  and unread small repositories; no numeric bound.
- "duplicate applied after slot migration retry idempotent client session dedup migrate shard issue": one
  relevant hit (H14); the rest unrelated.
- "virtual actor persistence engine rust thread-per-core io_uring actor state in place WAL checkpoint": titles
  only (H20); nothing with a design document.
- "fault injection filesystem LD_PRELOAD without root O_DIRECT io_uring crash consistency testing lost
  writes": lsmkv (H9) was the only relevant hit; androm3da/libfaultinj and
  macstab/macstab-chaos-testing-libraries appeared by title and were not opened.
- "microsoft garnet cluster slot migration docs dev checkpoint AOF migration": the docs page (H18); checkpoint
  pages not opened.

## Source list

RAW (exact text at branch head, 2026-12-19):
- https://raw.githubusercontent.com/dragonflydb/dragonfly/main/docs/aof.md
- https://raw.githubusercontent.com/dragonflydb/dragonfly/main/LICENSE.md
- https://raw.githubusercontent.com/etcd-io/etcd/main/server/storage/wal/decoder.go
- https://raw.githubusercontent.com/etcd-io/etcd/main/LICENSE
- https://raw.githubusercontent.com/hashicorp/raft-wal/main/README.md
- https://raw.githubusercontent.com/hashicorp/raft-wal/main/LICENSE
- https://raw.githubusercontent.com/facebook/rocksdb/main/utilities/fault_injection_fs.h
- https://raw.githubusercontent.com/facebook/rocksdb/main/db/log_format.h
- https://raw.githubusercontent.com/facebook/rocksdb/main/db/log_reader.cc
- https://raw.githubusercontent.com/apple/foundationdb/main/fdbrpc/include/fdbrpc/AsyncFileNonDurable.h
- https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/src/testing/storage.zig
- https://raw.githubusercontent.com/scylladb/scylladb/master/docs/dev/topology-over-raft.md
- https://raw.githubusercontent.com/cberner/redb/master/docs/design.md
- https://raw.githubusercontent.com/cberner/redb/master/LICENSE-MIT
- https://raw.githubusercontent.com/brv52/lsmkv/main/README.md
- https://raw.githubusercontent.com/brv52/lsmkv/main/docs/design.md
- https://raw.githubusercontent.com/b00tkitism/plinth/main/README.md
- https://raw.githubusercontent.com/b00tkitism/plinth/main/LICENSE
- https://raw.githubusercontent.com/FelixMiddelhoff/ravel/master/README.md
- https://raw.githubusercontent.com/FelixMiddelhoff/ravel/master/docs/known-limitations.md
- https://raw.githubusercontent.com/FelixMiddelhoff/ravel/master/LICENSE
- https://raw.githubusercontent.com/etcd-io/raft/main/tla/README.md
- https://raw.githubusercontent.com/microsoft/CCF/main/LICENSE
- https://raw.githubusercontent.com/jepsen-io/tigerbeetle/main/README.md
- https://raw.githubusercontent.com/jepsen-io/tigerbeetle/main/LICENSE
- https://raw.githubusercontent.com/pingcap/docs/master/pd-recover.md
- https://raw.githubusercontent.com/pingcap/docs/master/LICENSE
- https://raw.githubusercontent.com/databendlabs/openraft/main/openraft/src/docs/protocol/read.md
- https://raw.githubusercontent.com/databendlabs/openraft/main/LICENSE-APACHE
- https://raw.githubusercontent.com/PlatformLab/RAMCloud/master/src/UnackedRpcResults.h
- https://raw.githubusercontent.com/PlatformLab/RAMCloud/master/LICENSE
- https://raw.githubusercontent.com/apache/iggy/master/README.md

DIGEST (model summary; stored-copy date where the tool gave one):
- https://github.com/etcd-io/etcd/issues/22709 (2026-11-10)
- https://github.com/etcd-io/etcd/issues/23144
- https://github.com/dragonflydb/dragonfly/issues/8404 (2026-10-01)
- https://github.com/meta/rocksdb/issues/15914
- https://github.com/centrifugal/centrifuge/pull/644
- https://github.com/tikv/pd/pull/11515
- https://github.com/tikv/tikv/issues/12876 (2026-09-27)
- https://github.com/nats-io/nats-server/issues/7564 (2026-09-27)
- https://microsoft.github.io/garnet/docs/dev/cluster/slot-migration
