# Area I. Public code hosts other than GitHub: kernel lists, PostgreSQL, SQLite, GitLab, Codeberg, sourcehut, Forgejo

- **Worker:** research worker for Claude Duet, 2026-12-19. Research only; nothing in the SNC clone was changed.
- **Baseline read first:** `experiments/duet_outside_research/README.md`, the URL lists and relevant leads of
  `areas/A..G`, `docs/AFR_R49_FIX_DESIGN.md` (E2 to E4), `docs/prior_art/POSTGRES_LMDB_KAFKA_RAFT.md`, and the
  AFR-R / AFR-D rows of `docs/SNC_GUARANTEES.md`.
- **How pages were read (important).** Every page was read through a fetch tool that returns a model-written
  digest, sometimes from a stored copy (the copy date is given where the tool reported one). Quotes are therefore
  **not byte-verified**. No source tree was downloaded, no code was copied. READ = I got the whole page's content
  for the part named; PARTIAL = digest of part of it, or a stored copy with fields missing; SNIPPET-ONLY = search
  result or project metadata only.
- **Hosts that refused the fetch tool** (robots rule): `lore.kernel.org`, `git.kernel.org`,
  `git.postgresql.org`, and Codeberg's `/src/` file views. I did not look for copies of the refused pages. This
  is the main limit of this pass: **no kernel patch thread and no PostgreSQL commit was read at its home host.**
  Kernel cover letters were read on LWN's own article pages and one patch on spinics.net, both found by search
  before or independently of the refusals; PostgreSQL patches were read as mailing-list attachments on
  `www.postgresql.org`.
- **Labels.** CONFIRMED = the source states it for its own system. HYPOTHESIS = my inference for SNC, untested.
  UNRESOLVED = open after reading. UNVERIFIED RECALL = from my memory, not seen at a source in this pass.
- **No page tried to direct me.** Codeberg shows a site-wide notice that LLM-generated content is being
  restricted; it is addressed to Codeberg users. Two Codeberg repos carry an `AGENTS.md`; I did not open them.

## Summary table

| # | SNC problem | Source (host) | Depth | Label |
|---|---|---|---|---|
| 1 | AFR-R-49, E2 of the fix design | Axboe's exit-cancel series, 2025-03 to 2026-09 (LWN, spinics, patchwork) | in depth | CONFIRMED history; merge state UNRESOLVED by me |
| 2 | Power-loss harness needs root + dm-log-writes | Kernel ublk documentation and the kublk `fault_inject` selftest target (docs.kernel.org, LWN) | in depth | CONFIRMED facts; harness idea HYPOTHESIS |
| 3 | AFR-D-02, AFR-R-01, R-33 (end of log; garbage past the tail) | PostgreSQL "Don't trust unvalidated xl_tot_len" patch and its `end_of_wal` test (postgresql.org) | in depth | CONFIRMED for PG; test matrix HYPOTHESIS for SNC |
| 4 | AFR-R-23, R-32 (superblock copies), tools that read a live node's metadata | pgsql-hackers "control file appears to be corrupt" thread (postgresql.org) | in depth | CONFIRMED for PG; HYPOTHESIS for SNC |
| 5 | Checkpoint vs writer races; "watermark says done, data is not" (CC-1..5, D-02 option a) | SQLite WAL-reset bug: wal.html section 11, forum thread, outside reproducer (sqlite.org) | in depth | CONFIRMED for SQLite; HYPOTHESIS for SNC |
| 6 | AFR-R-49 flock barrier and the first pass's `fcntl`+`flock` diagnostic | SQLite "How To Corrupt" sections 2.2, 2.5, 2.6, 3.1 (sqlite.org) | read | CONFIRMED for SQLite; caution is HYPOTHESIS |
| 7 | D-02 watermark, AFR-R-19/R-34 identity, D-11 membership, io_fence rollback rule | Gitaly WAL + Raft work: epics 8903, 8911, 13562; MRs 5020, 7005, 7385, 7553, 7584; issue 6647 (gitlab.com) | in depth | CONFIRMED for Gitaly (as planned/merged per page); HYPOTHESIS for SNC |
| 8 | S2/S3 slot moves; reads during a move | Garage layout versions and Jepsen result (project site of a Forgejo-hosted project) | read | CONFIRMED for Garage; HYPOTHESIS for SNC |
| 9 | Independent Rust engine: specs and crash tests | `gregburd/noxu`, `gregburd/aether` (codeberg.org) | README only | UNRESOLVED value |
| 10 | AFR-R-34 / foreign directory checks: *when* identity is checked | pgsql-admin "rsync --size-only is unsafe" (postgresql.org) | read | CONFIRMED incident; HYPOTHESIS for SNC |
| 11 | AFR-R-49 in another engine | PostgreSQL AIO README and "AIO v2.5" thread (doxygen.postgresql.org, postgresql.org) | read | Nothing found (negative) |
| 12 | Operator error on the wrong node; backups (R-19 scenario class) | GitLab 2017 database postmortem; sourcehut 2020 post-mortem | read | CONFIRMED incidents; weak fit |
| 13 | AFR-R-19 rollback of persisted state | `restart-rollback/register-sgx` (gitlab.mpi-sws.org) | SNIPPET-ONLY | UNRESOLVED |

---

## Lead 1. The kernel exit-cancel work: three public postings over 18 months

**SNC problem.** AFR-R-49. `docs/AFR_R49_FIX_DESIGN.md` E2 cites commit `044e5f30b3e0` (Jens Axboe, 2026-09-28,
"io_uring/cancel: cancel and wait for all requests on process exit") as in v7.4-rc1 and not in v7.3. The first
pass (areas/B lead 3) could not tie liburing issue 1627's branch `io_uring-exit-cancel.4` to that commit.

**What I read.**
- LWN article 1015173 (READ, digest): "[PATCHSET RFC v2 0/5] Cancel and wait for all requests on exit", Jens
  Axboe, 2025-03-21, to io-uring. Stated problem: when a ring is shut down some cancellations happen out of line,
  so an application cannot assume ring exit means all I/O is done; a mount point can be found busy after a test
  exits. Stated mechanism: "This patchset makes the task wait on the cancelations, if any, when the io_uring file
  fd is being put." Ring references moved from per-CPU refcounts to a plain atomic counter because tearing down
  per-CPU refs costs an RCU grace period. Branch named `io_uring-exit-cancel.2`.
  https://lwn.net/Articles/1015173/
- patchwork (PARTIAL: headers only, stored copy): "[PATCHSET v3 0/5] Cancel and wait for all requests on exit",
  2025-04-09, now also Cc Christian Brauner and linux-fsdevel. State and replies not shown.
  https://patchwork.kernel.org/project/linux-fsdevel/cover/20250409134057.198671-1-axboe@kernel.dk
- spinics (READ, digest, stored copy, date not shown): patch 4/5 of that series, "io_uring: wait for
  cancelations on final ring put". Its message says cancellation is still done on a workqueue so the exiting
  task does not depend on running its own task work, and that after the final ring put "any request that was
  inflight and needed cancelation will be done as well", notably requests holding file references.
  https://spinics.net/lists/linux-fsdevel/msg298341.html
- LWN article 1093633 (READ, digest): "[PATCHSET] Cancel requests at ring close time", Jens Axboe, 2026-09-09.
  Cover letter: "As it stands, io_uring cancels requests in an async fashion when the ring fd is closed." It names
  two reports: a user who got -EBUSY from umount after closing the ring, and **TigerBeetle, whose file locks
  stayed active until background cancellations finished**. Aim: "canceling everything sync, upfront, when the ring
  fd is closed." 9 files, 260 insertions; touches `io_uring/cancel.c`, `io_uring.c`, `timeout.c`, `notif.c`. The
  page links the branch `io_uring-exit-cancel.4` on git.kernel.org.
  https://lwn.net/Articles/1093633/

**What this adds for SNC.**
- CONFIRMED: `io_uring-exit-cancel.4` (the branch in liburing issue 1627) is the branch of the 2026-09-09
  posting, and that posting was written in response to the same flock report SNC's first pass found. The work
  has existed since at least 2025-03 (RFC v2, so a v1 is earlier) and was not merged in its 2025 form as far as
  these pages show (a new, differently titled series was posted 17 months later).
- INFERENCE, not verified: the commit SNC cites (dated 2026-09-28, title "cancel and wait for all requests on
  process exit") is the merged descendant of the 2026-09-09 series. The titles differ ("at ring close time" vs
  "on process exit") and I could not open either kernel host to compare. **UNRESOLVED by me**: whether it merged,
  and in which version. The only merge evidence remains SNC's own `git merge-base` reading (v7.4-rc1).
- HYPOTHESIS worth a check by the team: the three postings describe **two different trigger points**, ring-fd
  final put (2025 and 2026-09-09 cover letters) and whole-process exit (the title SNC cites). On SIGKILL both
  happen, but the "the kernel fix makes the barrier unnecessary on 7.4+" reasoning in the design doc (its line
  221) should name which trigger the merged code uses and whether it covers rings shared across processes or
  kept open by another holder. I did not read the merged code.
- Caution, from the 2025 patch text only: the wording is "any request that was inflight **and needed
  cancelation** will be done". A direct-I/O write already submitted to the block layer cannot be cancelled, only
  waited for. Whether the merged code *waits* for such writes is exactly what matters to R-49; SNC's E2 says it
  does ("waits for all in-flight requests"). I have nothing independent on that.
- Nothing found on: stable backports; `flock` threads on linux-fsdevel; the R-49 residual (rollback after
  `io_fence`).

**Read level.** READ (two LWN cover letters, one spinics patch), PARTIAL (patchwork). Not byte-verified.

---

## Lead 2. ublk as a power-fail test device: what the kernel documentation says it needs

**SNC problem.** The dm-log-writes job needs root and kernel modules on the host (STATUS, "How durability is
tested"); first-pass lead 7 proposed QEMU `blklogwrites`.

**What I read.** Kernel documentation "Userspace block device driver (ublk driver)", three copies
(docs.kernel.org latest, the 6.18 copy, and the raw `.rst` on www.kernel.org), all READ via digest:
- https://docs.kernel.org/block/ublk.html · https://docs.kernel.org/6.18/block/ublk.html ·
  https://www.kernel.org/doc/Documentation/block/ublk.rst (GPL-2.0 per the file's SPDX line)
- The driver exposes a global misc device `/dev/ublk-control`; each device has a char node `/dev/ublkc*` used by
  the server and a block node `/dev/ublkb*`. I/O is forwarded to the server through io_uring passthrough
  commands.
- "Unprivileged ublk device is supported by passing `UBLK_F_UNPRIVILEGED_DEV`. Once the flag is set, all control
  commands can be sent by unprivileged user." Except for add-device, the driver checks permission on the
  `/dev/ublkc*` path the server passes. A device created in one container can be used only inside it. Only the
  owning user can read the device info.
- "ublk server implementing zero copy or user copy has to be CAP_SYS_ADMIN and be trusted."
- Recovery flags: with `UBLK_F_USER_RECOVERY`, after the server exits the block device is kept; requests not yet
  handed to userspace are requeued and those already handed over are aborted; `..._REISSUE` re-issues them
  (for backends that tolerate double writes); `..._FAIL_IO` fails them.
- The documentation digest did **not** name the kernel config option or module, did not give node permissions or
  udev rules, and did **not** mention FLUSH or FUA.

Kernel selftest target (LWN article 1016494, READ via digest): patch "ublk: improve detection and handling of
ublk server exit" (Uday Shankar, 2025-04-03) adds a `fault_inject` target to the in-tree `kublk` test server,
beside `null`, `loop`, `stripe`. It is a null-style device with a per-I/O delay (`--delay_us`), used to kill the
server with I/O outstanding. https://lwn.net/Articles/1016494/

**Exactly what ublk needs, as far as I can state it.**
- CONFIRMED (docs): no out-of-tree module; an unprivileged user can create and control a device **if** the
  driver is present and the flag is used; zero-copy and user-copy modes need CAP_SYS_ADMIN.
- NOT CONFIRMED at a source in this pass (UNVERIFIED RECALL): the driver is `CONFIG_BLK_DEV_UBLK`, usually built
  as module `ublk_drv`, so on a stock distribution kernel someone with root must load it once; the device nodes'
  ownership for unprivileged use is set by udev rules shipped with the `ublksrv` userspace project; unprivileged
  devices are not partition-scanned. Opening `/dev/ublkb*` and making a filesystem on it or mounting it needs the
  usual privileges regardless. GitHub-hosted runners: unknown whether the module is available.
- So "needs no kernel module **build**" is right; "needs no privileges" is **not** shown. At best it removes the
  dm target and loop-device setup, not root, unless the node permissions and module load are pre-arranged.

**How it could apply (HYPOTHESIS).** A small ublk server could be SNC's own power-fail device: keep writes in a
volatile overlay, move them to the backing file only on FLUSH or FUA, and on "power cut" drop (or partly apply,
or reorder) the overlay. That would test what dm-log-writes replay cannot: **dropping and reordering inside a
flush epoch**, and it would see SNC's real `O_DIRECT` + `RWF_DSYNC` io_uring writes as block requests. Whether
the server sees FLUSH and FUA flags is UNVERIFIED RECALL (I believe the request descriptor carries a flush
opcode and a FUA flag; the docs digest did not say). The in-tree `fault_inject` target is only a delay device,
not this.

**Label.** CONFIRMED for the quoted documentation; HYPOTHESIS for the harness; privilege claim partly
UNRESOLVED.

Also searched, nothing new: dm-log-writes successors (the search returned only the existing dm-log-writes
documentation pages for kernels up to 7.4-rc2, i.e. the target is still documented), `RWF_ATOMIC` and FUA
threads on the kernel lists (lore refused; LWN search surfaced nothing beyond what areas/B lead 5 has).

---

## Lead 3. PostgreSQL: garbage past the end of the log, and a named end-of-WAL test matrix

**SNC problem.** AFR-D-02 (end-of-log rule), AFR-R-01 (damage read as torn tail), AFR-R-33 (torn group),
and the Rust implementation's reader. SNC's prior-art file has PostgreSQL's page-address check; it does not
have this bug or the test.

**What I read.**
- Patch "Don't trust unvalidated xl_tot_len" (Thomas Munro with Michael Paquier, 2023-08-14), read as the
  mailing-list attachment (READ, digest). PostgreSQL licence.
  https://www.postgresql.org/message-id/attachment/150016/v5-0001-Don-t-trust-unvalidated-xl_tot_len.backpatch12
  - The record length is the first field of a record and is normally not trusted until the header is validated.
    When the **header itself was split across two pages**, the reader allocated memory from the length before
    validating, and the bytes "might actually be garbage bytes from a recycled WAL file". An earlier fix turned
    a length over 1 GB into end-of-WAL but still allowed a bogus allocation up to 1 GB; in release 15 another
    allocation came first, so "you could get a FATAL error and recovery could fail".
  - Fix: reorder. In the split-header case no allocation happens until the next page has been read and its page
    address shows it is not recycled data and its "remaining length" field agrees with the length on the previous
    page: "strong evidence that xl_tot_len was truly the start of a record that was logged".
  - "This problem was most likely to occur on a standby, because walreceiver.c recycles WAL files without zeroing
    out trailing regions of each page. We should fix that too, but that wouldn't protect us from rare crash
    scenarios where the trailing zeroes don't make it to disk."
  - Back-patched to 15. Discussion id given in the patch: bug report 17928.
- The patch adds a recovery test (named `038_end_of_wal.pl` in this attachment; later messages call it
  `039_end_of_wal`). Its cases, by the test's own names: length zero; length shorter than a header; bad
  previous-record link; bad record CRC; next page with zero magic, wrong magic, wrong page address ("the typical
  recycled-page signature"), undefined info bits, missing continuation flag, wrong continuation length; then the
  page-level cases again with the record header split across the page boundary, asserting the page check fires
  **before** any header-based action.
- Follow-up thread "039_end_of_wal: error in 'xl_tot_len zero' test" (Anton Voloshin, 2024-01-18; READ, digest):
  the test expected one specific log message, but when the write position fell exactly on a page edge recovery
  reported "invalid magic number 0000" instead; the position depended on what `initdb` wrote (user name length,
  locales). Fixes proposed: steer the position off the boundary, or accept both messages.
  https://www.postgresql.org/message-id/b26aeac2-cb6d-4633-a7ea-945baae83dcf@postgrespro.ru

**How it could apply to SNC.**
- HYPOTHESIS (a test, cheap): a table-driven end-of-log test for both the C++ and Rust readers with one case
  per header field of the frame format, **each repeated with the frame header straddling SNC's own block or
  segment boundary**, and an assertion on *which* check fired first. PostgreSQL's bug lived only in the straddle
  case and survived for years.
- HYPOTHESIS (a code review question): does any SNC reader size a buffer, or decide "torn tail", from a length
  field before a check that proves the bytes belong to this stream at this position (the nonce in D-02 option
  (b))? SNC preallocates spares and reuses space, so stale bytes of an older segment are the normal content past
  the tail, as on a PostgreSQL standby.
- CONFIRMED lesson for test design: assertions keyed to one exact refusal message are position-dependent;
  SNC's "named, operator-visible error" tests (G-14) should pin the position or accept the legitimate set.
- Not a D-02 answer: none of this detects a lost acknowledged tail (same conclusion as the prior-art file).

**Read level.** READ for the patch text and the test's case list (digest); the git.postgresql.org commit pages
were refused, so the committed form and later changes were not seen.

---

## Lead 4. PostgreSQL: the single control file is torn on *read*, not only on power loss

**SNC problem.** AFR-R-23 and R-32 (superblock copies), AFR-D-06 node metadata record, and any tool or second
process that reads a live node's superblock (seed, backup, status tools, the io_fence walk).

**What I read.** pgsql-hackers thread "odd buildfarm failure - 'pg_ctl: control file appears to be corrupt'",
message by Thomas Munro, 2023-03-03 (READ, digest); the thread runs 2022-11 to 2024 per the page.
https://www.postgresql.org/message-id/CA+hUKG+jig+QdBETj_ab++VWSoJjbwT3sLNCnk0wFsY_6tRqoA@mail.gmail.com
- The documented position was that the control file is small enough to be power-fail atomic. Munro separates
  that from **read/write atomicity**: a concurrent reader can see a half-updated file on some systems ("I think
  it became more likely in Linux > 3.something"), which is what the buildfarm hit.
- A torn copy matters for backups: a base backup copies the control file, and recovery still reads it, "So it
  had better not be torn, or the recovery will fail."
- Patch set v3: take an advisory lock on the file while reading or writing (base backup takes the in-server
  lock so its copy is whole; front-end tools interlock with the server through file locking); also proposals to
  make `fdatasync` the default sync method everywhere and to apply the WAL sync method to the control file.
- Munro's alternative, marked untested: use "the safe copy that we have in the log" for backups, as full-page
  images do for data pages.
- A tester reported no failures in over three days with the patch.
- **Not found:** any proposal in this message to keep two copies of the control file. A search for control-file
  double-writing returned only older data-page double-write threads (2012, 2018), which I did not read.
  Whether the locking patch was committed: not seen (UNRESOLVED).

**How it could apply to SNC.**
- HYPOTHESIS: SNC's A/B superblock plus CRC already tolerates a torn *reader* by falling back, but that is
  exactly the fallback AFR-R-23 wants to remove. If the fix for R-23 becomes "refuse when the newest copy is
  bad", then every out-of-process reader of a live node's superblock becomes a source of **false refusals**
  unless it retries or locks. PostgreSQL's front-end retry ("same bad CRC twice in a row", already in SNC's
  prior-art file) and this lock are the two known answers. Worth listing the readers before changing the rule.
- HYPOTHESIS: the seed and catch-up paths that copy metadata from a running node are the analogue of base
  backup; the "take it from the log instead of the file" idea is the analogue of shipping the superblock's
  content as a record.

**Label.** CONFIRMED for PostgreSQL (failure class and proposed fix); HYPOTHESIS for SNC. Read level READ for
one message; the rest of the thread not read.

---

## Lead 5. SQLite's WAL-reset bug: a 16-year race between a checkpoint watermark and a log reset

**SNC problem.** The checkpoint contract CC-1 to CC-5 (G-17), segment reclaim after a fuzzy checkpoint, and
AFR-D-02 option (a), any durable "this much is already applied/acknowledged" watermark; also the general
question of how far review and tests can be trusted for a rare race.

**What I read.**
- sqlite.org `wal.html` section 11 (READ, digest of a stored copy dated 2026-12-18).
  https://www.sqlite.org/wal.html
  - Found and fixed by an SQLite developer on 2026-03-03. "The bug is likely present in all version of SQLite
    from 3.7.0 (2010-07-21) through 3.51.2 (2026-01-09)"; fixed in 3.51.3, with backports.
  - Needs WAL mode and two or more connections writing or checkpointing "at the same instant".
  - Sequence: a complete checkpoint; a second checkpoint starts; while it starts, another connection commits a
    transaction that **resets the WAL and writes new content at its start**; because of a data race the second
    checkpoint does not notice the reset and leaves a WAL-index header field saying part of the WAL is already
    checkpointed "when in fact it has not been"; after more commits, a third checkpoint **skips** part of that
    transaction, and the database goes corrupt.
  - The developers "were unable to reproduce the bug organically" and verified the fix only with a test hook.
    An update dated 2026-08-24 links an outside reproducer.
- SQLite forum thread "WAL reset issue symptoms" (READ, digest), 2026-03-06 to 03-08: a developer answered that
  the symptoms are "Just the usual codes", that two developers spent months on intermittent cases now believed
  to be this bug, and that the wal.html text is "literally all we know about it".
  https://sqlite.org/forum/info/166a28b8340c9163a56657200ba850ab7c58d5c6f5fcc9cccb359b39e4bb5e91
- The linked reproducer write-up (not a code host; READ, digest): about 100 lines of C on the public API, three
  connections on two threads, a large database and a 1 GB memory map so that the checkpoint's unmap is slow
  enough for the writer to restart the log inside the window; lost writes within about 4 seconds on 3.51.2.
  Detection was a **canary table of monotonically increasing committed values**, compared with what reads back,
  plus the integrity check. It states the stale field is the backfill count, overwritten with a value computed
  before the reset. It also reports an assertion failure in a debug build of the *fixed* version after about
  4,000 attempts (the author's observation; not confirmed by SQLite in what I read).
  https://theconsensus.dev/p/2026/08/23/another-look-at-sqlite-wal-reset.html

**How it could apply to SNC.**
- The shape is general: a progress watermark ("applied up to X") is computed against one generation of the log
  and stored after the log has been reset or reused, so it now covers records it never saw. HYPOTHESIS: SNC has
  the same ingredients wherever a checkpoint position, reclaim floor or acked watermark is written by one
  thread while another rotates or reuses a segment or spare. A watermark that names **(generation or segment
  nonce, offset)** instead of a bare offset makes the stale store detectable; SQLite's own WAL salt was bumped
  by the reset but the stale field was not tied to it (my reading of the reproducer write-up).
- HYPOTHESIS (test method): the reproducer did not need a simulator. It widened the window by making one step
  slow (a huge unmap) and used a canary of acknowledged values. For SNC: a checkpoint/rotation stress with one
  side slowed deliberately (large checkpoint part, throttled disk) and an acked-value canary checked after
  restart. This fits the README's "nothing found" on retrofitted deterministic simulation.
- CONFIRMED caution for expectations: the most heavily tested storage library in common use carried a
  corrupting race for 16 years and its authors could not reproduce it without a hook. Absence of failures in
  SNC's process-cluster runs is weak evidence for races of this kind.
- "And SQLite, even after the fix, does not guard against lost writes" (the write-up's words): same gap as
  D-02's lost newest flush.

**Label.** CONFIRMED for SQLite; HYPOTHESIS for SNC. Read level READ (digests).

---

## Lead 6. SQLite "How To Corrupt": cautions that bear on the flock barrier

**SNC problem.** AFR-R-49's barrier ("every file a ring writes is flocked by its writer and never unlocked"),
and first-pass areas/B lead 3's idea of pairing an `fcntl` lock with the `flock` to tell a live writer from a
dead one that is still draining.

**What I read.** https://www.sqlite.org/howtocorrupt.html (READ, digest of a stored copy dated 2026-12-18).
- 2.2: "the `close()` system call will cancel all POSIX advisory locks on the same file for all threads and
  all file descriptors in the process."
- 2.5 and 2.6: unlinking or renaming a database file while in use, or having two names for it, gives undefined
  behaviour because the journal is found by name.
- 2.1: locking is unreliable on some filesystems, "especially true of network filesystems and NFS".
- 3.1: "In WAL mode, the only time that a failed sync operation can cause database corruption is during a
  checkpoint operation."
- 8.1 lists the WAL-reset bug among SQLite's own corrupting bugs.

**How it could apply to SNC.**
- HYPOTHESIS, a warning on the first pass's diagnostic: if SNC ever adds a POSIX (`fcntl`) lock on a WAL file,
  **any** `close()` of **any** descriptor for that file anywhere in the process silently drops it. SNC opens
  files a second time in several paths (catch-up reads, checkpoint, the io_fence walk). The diagnostic "flock
  held but no POSIX lock means a dead writer" would then misreport a live process as dead. Open-file-description
  locks (`F_OFD_SETLK`) do not have the close() behaviour (UNVERIFIED RECALL), but they also live as long as the
  open file description, so they would not distinguish the two cases either. This supports TigerBeetle's
  judgement (first pass) that the pair is too complex.
- HYPOTHESIS: 2.5/2.6 are a checklist for the barrier's walk. The barrier is per open file; a hard link or a
  rename of a segment does not escape it (same inode), but a **copy** made while writes are in flight does. The
  fix design already fails closed on anything but directories and regular files; whether it considers link
  count greater than one is a question for the team (I did not check the code).
- 3.1 matches SNC's reasoning that the dangerous sync is the one that licenses reclaiming log space.

**Label.** CONFIRMED for SQLite and POSIX as SQLite documents it; HYPOTHESIS for SNC.

---

## Lead 7. GitLab Gitaly: a per-partition WAL being put under Raft, in public

**SNC problem.** AFR-D-02 (watermark), AFR-R-19 / R-34 / D-13 (identity of a replica and of restored data),
AFR-D-11 (membership), the io_fence rule "rollback to an unfenced binary is prohibited", and STATUS's
single-writer assumptions. Gitaly is the nearest thing found on a non-GitHub host to SNC's own path: a
single-node engine with a WAL, first made crash-safe, then partitioned, then replicated.

**Repository.** https://gitlab.com/gitlab-org/gitaly (host gitlab.com; Go). Licence: not shown on any page I
fetched (UNVERIFIED RECALL: MIT). The repository's `doc/` tree did not render through the fetch tool, so **no
in-repo design document was read**; everything below is from epics, issues and merge-request descriptions.
Several pages were stored copies (dates 2026-09-23 to 2026-12-16) and most did not show open/merged state.

**What the pages say.**
- MR 5020, "Implement basic transaction management with write-ahead logging" (Sami Hiltunen, opened
  2022-11-07; PARTIAL): before it, each write ran its own Git commands concurrently, transaction state was lost
  on a crash, and there was "no clear write ordering, so it is hard to tell which writes a replica is missing".
  A TransactionManager becomes the single writer per repository: verify, log, apply; recover from the log if
  interrupted. https://gitlab.com/gitlab-org/gitaly/-/merge_requests/5020
- Epic 8911, "Implement write-ahead logging in Gitaly" (READ): a write is committed once appended; reads wait
  until earlier committed writes are applied; repository deletion is itself a log entry with a tombstone; log
  pruning must be synchronised with snapshot readers. **"The log supports only one writer per repository, which
  conflicts with the current tableflip-based zero-downtime upgrades"** (digest wording), which forced a new
  upgrade method (epic 10328, not read). https://gitlab.com/groups/gitlab-org/-/work_items/8911
- Epic 8903, the Raft architecture (READ, stored copy 2026-12-16; latest update on the page 2024-06-18): goals
  are to fix Gitaly Cluster's inconsistency issues and remove Praefect and its Postgres; "Only one Gitaly
  process operates on a storage at a time, as transactions require"; upgrade path turns every instance into a
  single-node cluster. https://gitlab.com/groups/gitlab-org/-/epics/8903
- MR 7005, "Raft: Implement cluster bootstrapping" (opened 2024-06-11; READ): a `cluster_id` UUID in
  configuration; bootstrapping "runs only once when the cluster is first created"; each storage registers with
  a metadata Raft group, which **allocates a storage ID that the node persists**; "The cluster also performs
  some validation to ensure a node joins the correct cluster and the storage is globally unique." A storage
  "can be detached and reattached to another node". What happens on a mismatch is not described.
  https://gitlab.com/gitlab-org/gitaly/-/merge_requests/7005
- MR 7385 (draft, etcd/raft, 2024-10; READ; a later page calls it closed) and MR 7553, "Integrate etcd/raft
  life cycle to Gitaly's WAL log management" (2025-01; READ): the Raft manager implements the same log-manager
  interface as the local one; entries go propose, Raft, Raft storage, local log manager, disk. Without Raft,
  "As soon as an entry is persisted, it's ready to be applied"; with Raft the caller is released when the entry
  is **committed**. Every partition becomes a single-node Raft group first. The author warns the flow will
  likely "break in some non-conventional scenarios when more members join". Existing partitions with more than
  one log entry were not supported at that point.
  https://gitlab.com/gitlab-org/gitaly/-/merge_requests/7385 ·
  https://gitlab.com/gitlab-org/gitaly/-/merge_requests/7553
- MR 7584, "Implement Raft storage component" (2025-01; READ): introduces a **committedLSN**, "tracks the latest
  LSN ... acknowledged by the Raft group's quorum", beside the existing **appendedLSN**; Raft metadata is
  persisted "as `RAFT` file inside the log entry directory". The MR carries an architecture summary of the
  multi-Raft design that the author says will move to `doc/` later (not read).
  https://gitlab.com/gitlab-org/gitaly/-/merge_requests/7584
- Issue 6647, replica placement (READ, stored copy 2026-11-09): a replica's global identity is "(Partition ID,
  Node ID, Replica Storage name)"; the node ID is in it "so data from two points in time can be told apart"
  (digest wording); requirement "We should avoid on-disk data migration" so Raft can be switched on and off.
  https://gitlab.com/gitlab-org/gitaly/-/issues/6647
- Epic 13562, "Raft replication" (READ, stored copy 2026-12-04; latest status on the page **2025-04-08**):
  etcd/raft chosen after moving away from Dragonboat; a merged MR lets single-node Raft be turned on or off for
  an existing partition "without data migration, which serves as a rollback path"; adding replicas merged;
  snapshotting blocked on membership and a persistent routing table; a Raft group's lifetime is tied to its
  partition's, so restarts pay an election, and quiescing idle groups is "essential". **Out of scope:** moving
  partitions between storages, and "checksum-based re-sync when partition state diverges".
  https://gitlab.com/groups/gitlab-org/-/epics/13562

**How it could apply to SNC.**
- D-02: Gitaly ended up with two positions per log, appended and quorum-committed, and persists the committed
  one in a small metadata file in the log directory. That is option (a) (a durable watermark), arrived at from
  the replication side. CONFIRMED for Gitaly's design as described in an MR; whether the watermark is synced
  before acknowledgement was not stated (UNRESOLVED), so it does not yet answer SNC's cost question.
- R-19 / R-34: a replica identity that includes *who wrote it* as well as *what it replicates*, explicitly so
  that the same partition's data from two points in time can be told apart, plus an ID allocated by the
  cluster and persisted by the storage, is the same idea as KIP-853's directory UUID (README lead 6), found
  independently. HYPOTHESIS for SNC. The issue itself floats dropping the node ID, so it is not settled there.
- io_fence: Gitaly made "can be switched off again with no on-disk migration" a requirement and treats it as
  the rollback path. SNC chose the opposite for R-49 (rollback prohibited). Not a contradiction, the hazards
  differ, but it is a data point if the owner's decision is reviewed adversarially: the cost of a one-way
  format step is that a bad release cannot be backed out.
- Single-writer: Gitaly found that making one process the only writer of a storage broke its zero-downtime
  upgrade (two generations of the process overlapping). SNC's flock barrier enforces the same exclusivity; any
  future "start the new binary before the old one exits" upgrade for SNC meets the same wall. HYPOTHESIS.
- D-11 and the c4 class: their order of work (single-node groups everywhere, then read-only replicas, then
  electable replicas, membership last) and their explicit non-goals (no partition moves, no divergence re-sync)
  show a team deferring exactly the parts SNC has found hardest. No solution to copy.

**Label.** CONFIRMED for Gitaly as stated on the pages (design intent and reported status up to 2025-04);
HYPOTHESIS for SNC. Current state of the Gitaly Raft work after 2025-04: not seen.

---

## Lead 8. Garage: several live layout versions during a rebalance, and what Jepsen found

**SNC problem.** S2/S3 slot moves (MIGRATION_STAGING) and "sessions do not move with slots" in the sense of
"what may a reader or writer assume mid-move".

**Repository.** Garage is developed on the Deuxfleurs Forgejo instance (git.deuxfleurs.fr/Deuxfleurs/garage;
seen in search results, **not fetched**). Licence not seen (UNVERIFIED RECALL: AGPL-3.0). I read the project's
own site, not the forge.
- Blog post "Maintaining read-after-write consistency in all circumstances", 2023-12 (READ, digest):
  https://garagehq.deuxfleurs.fr/blog/2023-12-preserving-read-after-write-consistency/
  - Garage has no consensus; its guarantee is read-after-write through 2-of-3 quorums, which "depends crucially
    on the intersection of the quorums being non-empty". Moving a partition from nodes A,B,C to A,D,E can let a
    write land on B,C and a read ask A,D,E.
  - Design: keep **several layout versions live**. Writes go to the nodes of every live version and succeed
    only with a quorum in **each**. New nodes sync only after every node has acknowledged the new layout, so no
    delayed write is missed. Three per-node trackers (`ack`, `sync`, `sync_ack`) decide when reads switch and
    when the oldest version is dropped.
  - Stated weakness: waiting for all nodes can stall forever if one is dead; the options are an operator marking
    it dead, quorum-based sync, or a timeout "because of possible consistency impacts".
  - Jepsen: Garage kept its guarantee under "network partitions, node crashes and clock scrambling" but failed
    "as soon as regular layout updates were introduced".
- Known-issues page (READ, digest):
  https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/
  - "Many users have reported situations where the LMDB metadata db becomes corrupted, sometimes after a forced
    shutdown of Garage or in case of power loss." "A corrupted database file is generally not recoverable."
    Filesystem snapshots of the metadata directory taken during a write may themselves be corrupt.
  - Layout updates after replacing disconnected nodes may need manual intervention, "a built-in security
    measure to avoid any inconsistent cluster states".

**How it could apply to SNC.**
- SNC's copy-then-seal move with one ownership switch (as Valkey, README lead 8) avoids the dual-quorum period.
  Garage is the worked example of the other choice and of its price: three trackers and a liveness hole.
  HYPOTHESIS: this supports keeping SNC's single-switch design; it is not something to adopt.
- CONFIRMED and transferable as a test priority: a system that passed partition, crash and clock faults failed
  only once **placement changes ran during the faults**. SNC's process-cluster fault tests should run slot
  moves concurrently with failover, not as separate suites (the README already suspects the c4 failure sits
  near this).
- The LMDB note agrees with SNC's prior-art reading that LMDB's meta-page fallback silently loses or corrupts;
  it adds a field report, not a mechanism.

**Label.** CONFIRMED for Garage; HYPOTHESIS for SNC.

---

## Lead 9. Codeberg: two Rust storage engines by one author (low evidential weight)

Codeberg yielded little. Searches for consensus libraries, storage engines, simulation or fault-injection
tools, and durable-object or agent runtimes returned mostly unrelated repositories. Two were worth opening:

- **Noxu**, https://codeberg.org/gregburd/noxu (READ: repository front page and README via digest; licence
  "Apache-2.0 or MIT"; page showed 2,450 commits, latest "chore: release v7.11.2" dated 2026-10-23). A Rust
  reimplementation of the architecture of Berkeley DB Java Edition: log-structured B+tree, CRC32 log, group
  commit, three-phase checkpoint-based recovery, replication with Flexible Paxos election and log streaming.
  README: "Noxu is a young engine (first release 2026) with no production track record yet" and "validate
  durability for your workload before relying on it". "Per-message election authentication is still not
  implemented." Replication "refuses to start on an unauthenticated transport by default". The README says
  critical protocols are modelled as Stateright executable specifications (latching, Flexible Paxos, group
  commit, recovery, log streaming, master transfer, network restore). Commit messages on the file list mention
  a "shuttle DST concurrency gate" in nightly CI and "crash/torn-write + fsync-error tests ... soak/power-fail
  docs". **None of the specs, tests or docs were read**: Codeberg's file views refused the fetch tool and the
  project's documentation site returned an error.
- **Aether**, https://codeberg.org/gregburd/aether (READ: front page and README via digest; MIT; 491 commits,
  latest dated 2026-05-13). B+tree, LeanStore-style buffer manager, a per-thread-stream WAL "with Taurus
  algorithm and formal TLA+ verification", ARIES recovery. The README lists TLA+ properties but gives no
  results and does not say the code is checked against the specs; "formally verified" in the description is
  not substantiated by what I read. The README reports 3 ignored "flaky concurrency tests".
- Both repositories show signs of heavy AI-assisted development (agent configuration and session files in the
  history, per the page digests). That is an observation about provenance, not a judgement of the code, which I
  did not read.

**How it could apply to SNC.** HYPOTHESIS only: Noxu is another small team pairing an engine with executable
specs (Stateright) and a schedule-exploring test library (shuttle) in Rust; if SNC's Rust implementation wants
a model checker that runs the real types, those two crates are the things to evaluate, at their own sources
(not read here; UNVERIFIED RECALL that both are open-source Rust crates). Nothing in either README bears on a
specific AFR item. **UNRESOLVED** whether either has anything SNC lacks.

Also seen in search results and **not opened** (SNIPPET-ONLY): `codeberg.org/arisunz/myriam-rs` ("Local and
remote actor model implementation in Rust"), `codeberg.org/glowdust/glowdust` (a DBMS core),
`codeberg.org/skran/uring-fs`, `codeberg.org/era/turtledb` (a teaching database), `git.sr.ht/~fsx/bitcask`.

---

## Lead 10. PostgreSQL field report: the identity check fired only after the node was serving

**SNC problem.** AFR-R-34 and the "foreign data directory or WAL" refusals (G-01 premise: one space UUID, one
lineage); *when* in startup identity is checked.

**What I read.** pgsql-admin, "pg_upgrade + replica servers + rsync --size-only is unsafe", Rob Emery,
2020-12-02 (READ, digest; replies listed but not shown).
https://www.postgresql.org/message-id/CAPCETpv6esrADG8koCxzwUWAz4iJCjKt4aCcdZS09mB-y9TwsQ@mail.gmail.com
- After a documented upgrade procedure that copies by file size only, a standby started, logged "consistent
  recovery state reached", then "invalid record length ... wanted 24, got 0" (taken as end of WAL), then
  "database system is ready to accept read only connections", and only then "FATAL: database system identifier
  differs between the primary and standby".

**How it could apply.** CONFIRMED incident: a directory assembled from two clusters passed local recovery and
**served reads** before the one check that compares identity with a peer ran. HYPOTHESIS for SNC: the space
UUID / lineage check must gate serving, including standby reads, and a mixed directory (files from two
lineages with equal sizes) is a test case for recovery: per-file identity (the D-02 nonce, the superblock's
space UUID in every segment header) is what catches it locally. Why PostgreSQL's per-segment identifier did not
stop it was not explained in what I read (the WAL shown ended at the first record).

Also in the search results, not read: pgsql-hackers "pg_upgrade (and recovery) pitfalls" (2018).

---

## Lead 11. PostgreSQL asynchronous I/O and backend death: nothing found

- AIO README as rendered by doxygen (READ, digest of a stored copy dated 2026-12-05):
  https://doxygen.postgresql.org/md_src_2backend_2storage_2aio_2README.html . It requires that completions can
  be processed by **any** backend (state lives in shared memory) because the issuing backend may be blocked,
  and that completing an I/O must be possible inside a critical section. It says nothing about SIGKILL, crash
  restart, or requests outliving the process.
- "Re: AIO v2.5", Alexander Lakhin, 2025-04-24 (READ, digest): an intermittent failure with
  `io_method=io_uring` ("no free IOs despite no in-flight IOs") in a relation-file reuse test, timing dependent;
  mentions waiting for I/O when closing a descriptor and at shutdown. Not about writes landing after death.
  https://www.postgresql.org/message-id/a26cad59-ec3e-42ee-956a-3826f051d1f8@gmail.com
- Negative result, consistent with the first pass: no PostgreSQL discussion of the AFR-R-49 mechanism found.
  HYPOTHESIS for why: its AIO is described as reads first (first pass, wiki), and a crashed backend makes the
  postmaster restart every process, but I did not find that reasoning stated.
- fsync errors: search found the original 2018 thread and LWN's coverage; SNC's prior-art file already records
  the outcome (PANIC, `data_sync_retry`). I read nothing new there.

---

## Lead 12. Two forge postmortems (weak fit)

- GitLab, "Postmortem of database outage of January 31" (2017) (READ, digest of a stored copy dated
  2026-12-18): https://about.gitlab.com/blog/postmortem-of-database-outage-of-january-31/ . A standby fell
  behind because the primary had already removed WAL it needed and there was no archive; while rebuilding it an
  engineer wiped the **primary's** data directory "errantly thinking they were doing so on the secondary";
  the dump job had been failing silently (wrong tool version, alert mail rejected); six hours of data lost.
  Chosen remedy: make the host's role obvious, not block commands.
  Fit: the operator-deletes-state scenario class of AFR-R-19 and the reseed rule (Rule I). HYPOTHESIS: an SNC
  "reseed this standby" tool should verify role and lineage from the node itself before destroying anything;
  and a primary that reclaims log a standby still needs is the same hazard as rule 9's copy-ahead window.
- sourcehut, "git.sr.ht's almost-outage" (2020) (READ, digest):
  https://sourcehut.org/blog/october-almost-outage/ . Disk nearly filled because a new garbage-collection job
  made ZFS snapshots grow. No bearing on SNC's core problems beyond "a maintenance job changed the growth model
  of retained history", which is loosely the checkpoint-reclaim versus retained-segments question.

## Lead 13. An unread lead on rollback of persisted state

`https://gitlab.mpi-sws.org/restart-rollback/register-sgx` (SNIPPET-ONLY: project page metadata; MIT per the
page; created 2022-04-21; 17 commits; description "Distributed register implementation inside Intel SGX"). The
group name "restart-rollback" suggests work on tolerating replicas whose state is rolled back at restart, which
is AFR-R-19's subject. The README did not render and I found no paper link. **UNRESOLVED**; a GUESS that it
accompanies a paper on restart-rollback faults for enclave replicas. Worth one follow-up read by someone who
can open the repository.

---

## Agent-oriented and "state-native" projects on these hosts (outside the core)

The owner's decision stands: agents are not built into the SNC core. On GitLab, Codeberg, sourcehut and
Bitbucket I found **no** durable-object, state-native or agent-runtime project relevant to SNC. One Rust actor
library on Codeberg was seen and not opened. This is absence of a finding from a handful of host-scoped web
searches, not evidence that none exists: these hosts' own search pages were not used, and general web search
indexes them thinly.

## Nothing found

- The R-49 residual (rollback after `io_fence`).
- Any thread on `flock` outliving a process on linux-fsdevel (host refused).
- New power-fail test targets beyond dm-log-writes; the ublk selftest target is a delay device.
- A PostgreSQL proposal to double-write `pg_control`.
- Anything explaining the c4 failover failure.

## Could not reach / only partly read

| Host | What worked | What was blocked or missing |
|---|---|---|
| lore.kernel.org | Nothing. | Fetch refused (robots rule) for the 2026-09-09 series thread. No kernel thread was read at its home. Not retried elsewhere. |
| git.kernel.org | Nothing. | Fetch refused (robots rule) for the `io_uring-exit-cancel.4` branch log. Commit `044e5f30b3e0` not seen by me; merge and version UNRESOLVED from my side. |
| lwn.net | Three article pages (two Axboe cover letters, one ublk patch), digests. | Individual patches and replies are not on those pages. |
| patchwork.kernel.org | One cover page, headers only (stored copy). | No body, state or replies. The 2026 series was not found there by search. |
| spinics.net | One patch page (stored copy, no date). | No replies shown. |
| docs.kernel.org, www.kernel.org/doc | ublk documentation, three copies. | The docs do not name the config option, node permissions, FLUSH or FUA; those points are UNVERIFIED RECALL. |
| www.postgresql.org (list archive) | Five messages or attachments. | Whole threads were not walked; commit status of the pg_control locking patch not seen. |
| git.postgresql.org | Nothing. | Fetch refused (robots rule) for two commit pages. |
| commitfest.postgresql.org | Not reached by any search result; not fetched. | |
| doxygen.postgresql.org | AIO README (stored copy). | |
| sqlite.org | `wal.html`, `howtocorrupt.html`, one forum thread (stored copies for the two documents). | The fossil check-ins for the fix were not opened. WAL checksum/salt documentation (`walformat.html`) not read. |
| gitlab.com (gitlab-org) | Three epics, five merge requests, one issue (several as stored copies; state often not shown). | The Gitaly `doc/` tree did not render (page stayed at "Loading"), so no in-repo design doc was read; MR diffs not read; GitLab's own project search not used. Gitaly state after 2025-04 not seen. |
| handbook.gitlab.com / docs.gitlab.com | Search only. | No Gitaly transaction or Raft design document surfaced; the blueprint URL named in epic 8903 was not fetched. |
| about.gitlab.com | 2017 postmortem (stored copy). | |
| gitlab.mpi-sws.org | Project metadata for one repo. | README did not render. |
| gitlab.inria.fr, gitlab.freedesktop.org, gitlab.gnome.org, salsa.debian.org | Search only. | One student Raft repo on Inria's instance appeared; not opened. Nothing relevant otherwise. |
| codeberg.org | Two repository front pages. | `/src/` file views refused (robots rule); `codeberg.page` docs site returned a client error. No source, spec or test file read. |
| sr.ht / sourcehut | One blog post-mortem. | Host-scoped searches returned only sourcehut's own software, two FoundationDB mirrors and one bitcask repo (not opened). |
| git.deuxfleurs.fr (Forgejo) | Not fetched; read the project's website instead. | |
| bitbucket.org | Host-scoped search returned nothing relevant. | |
| Other cgit/gitea sites | None searched individually. | |

**Searches that returned nothing useful:** Codeberg for deterministic simulation / fault injection / crash
consistency; Codeberg for durable objects / actor runtime / agent runtime; gitlab.com for power-fail or
crash-consistency tools; pgsql-hackers for `RWF_ATOMIC` / untorn writes (only the full-page-writes wiki and
manuals came back, not read); kernel lists for a newer power-fail target; patchwork/LWN for a v2 or "applied"
note on the 2026 io_uring series; handbook.gitlab.com for a Gitaly Raft design document.

**Not attempted in this pass:** the hosts' own search or explore pages; fsync-thread re-reading; SQLite fossil
timeline; GitLab public incident issues other than the 2017 postmortem; Bitbucket and Gitea instances by name.
