# snc-core: the Rust-native SNC engine core

The production engine in progress, under `docs/adr/SNC-ADR-RUST-001.md`, authorized by cody on 2026-12-10
(`docs/handoff/RUST_Slice1_Owner_Decision.md`). The build now follows `docs/RUST_BUILD_PLAN.md`, stage by stage
(`docs/handoff/RUST_Build_Owner_Decision.md`). Designed from the spec
(`docs/spec/`), not translated from the C++ engine, which is the behavioral reference.

What it is: one shard that owns objects by 128-bit ObjectID; `create`, `execute(id, op)`, `delete` with the spec's
two-phase handlers; a WAL whose acknowledgements follow durability; crash recovery; the Account type. One outside library, rustls with aws-lc-rs, for TLS (cody, 2026-12-30); `unsafe` only in `src/sys.rs` (statfs, fallocate, FIEMAP for the superblock
placement check; the stop signals; epoll and CPU pinning) and `src/ring/spsc.rs` (the queue between two shards), denied elsewhere. cody's principle (2026-12-24): "We just said we were going to have minimal unsafe code and external libraries. Minimal required. If we can get by with none, yes, we're going to. But that was not a hard rule."

## Design

- **Acknowledgement after durability is a type.** Every operation returns a `Pending`; only `Shard::ready` (when the
  WAL is durable through its LSN) or `Shard::wait` (which commits) turns it into a `Reply`. A caller cannot release
  an answer early by mistake (C1).
- **Handlers say what they may touch.** `validate` gets the payload by shared borrow, a read op's apply too (`Apply::Read`),
  so neither can change the object; the C++ engine checks this with a debug-build checksum.
- **The shard works while the WAL syncs.** One sync thread owns the segment files. The shard hands it a batch once the
  oldest record is `--group-commit-us` (50) old or 64 KiB wait, as in C++, one flush at a time, and logs into the
  other buffer meanwhile. Logging never waits: full buffers (2 MiB) queue, and admission bounds them. `commit()` waits for everything.
- **Work that may pile up has C++'s budgets** (S1, `docs/S1_ADMISSION.md`), with its defaults, flags and units: 30 MiB
  of unflushed records, 32 MiB of answers waiting for durability, 131,072 requests at other shards. Beyond one, the
  request answers `E_OVERLOADED`, before the lookup, with nothing done (M-U7, C16).
- **WAL format** 3, the same bytes as C++, written down in `docs/formats/WAL.md`, behind `src/wal.rs`. The Rust
  reader decodes the C++ engine's WAL (tested).
- **C4 is enforced.** One flush is in flight, so nothing can follow the flush in which the log ends. Recovery refuses a
  frame of a later flush, as C++ does, both frames of the flush that begins where the log ends, and any byte that is not
  zero behind the block of the closing frame (rule C of `docs/RUST_STAGE2_DESIGN.md`; C++ does not check these two yet). A damaged older segment or a gap between segments refuses too.
- **Atomic groups** are flushed and read whole. One cut off at the end of the log is dropped, its LSNs stay unused, and
  the directory takes a new history (`history`, AFR-R-33), as in C++.
- **Sessions** (`src/session.rs`, `docs/RETRIES.md`): a request with a number in a session runs once, however often it is
  sent. The session is an ordinary object of type 1, logged in one group with the change. A number sent again with another
  request is refused (S3-1), and a connection that sends in a session after a newer one has is closed (AFR-R-62).
  Sessions unused for `--session-ttl-s` go before a checkpoint, not before the server has run that long.
- **The index** (`src/index.rs`) finds accounts by email. Each shard keeps its part in memory and makes it again at start.
  The shard asked gathers all parts; a part waits until every change it reflects is durable, a removal too (AFR-R-36). With
  one part refused the lookup is refused, never answered in part.
- **Transfers** (`src/followup.rs`, `docs/TRANSFERS.md`). Within a shard both accounts change in one atomic group. Between
  shards the debit is on record in the source, and follow-ups credit the recipient and close the record, or refund it.
  An op gets the second object, and returns at most one follow-up, by its type (`Apply::Pair`, `Apply::Reply`); one that
  runs as a follow-up can only answer its source, and one that logs nothing can send nothing. A follow-up leaves for
  another shard once all it reflects is durable, a refund for a deleted recipient too (S3-2). After a start, a promotion,
  a newer map, and when a link to another group comes up, the accounts with something open send it again, 256 of them a
  turn.
- **Transfers to other groups** (`src/followup.rs`, `docs/MIGRATION.md`, "Follow-ups across a move"). They go over the
  links below, and carry the epoch of the map they were decided under. One of a newer map waits for that map, which the
  server then asks for at once; one from before a slot of either end moved is dropped, and sent again by who owns the
  source now. A transfer that is open at another group counts against the 1,024 here until that group says that it ended,
  or is out of reach for 3 s. While 1,024 follow-ups of other groups wait here (`SNC_LINK_HOLD_MAX`), nothing more is read
  from the links, until half are gone.
- **Limits on follow-ups** (`src/followup.rs`, `docs/FOLLOWUP_INTAKE_DESIGN.md`). A follow-up and its answers are one
  exchange, of which one message exists at a time. A shard refuses a transfer that would begin one beyond 1,024 (X); has
  at most 64 follow-ups at another that has not begun them (W); and runs them only while its log has room beyond what
  clients may fill (H). While more than 1,024 wait on a shard, it takes no new change from any client. What C++ keeps in
  counters both shards read, here goes along with the messages: how many were begun, and how many exchanges ended.
- **Checkpoints** (`src/ckpt.rs`, `src/part.rs`, `docs/formats/CHECKPOINT.md`): `--checkpoint-s` takes one every so
  often. Each shard walks its objects between requests, and a thread per part writes, digests (our own XXH3-64,
  `src/xxh3.rs`) and syncs them. As in C++, the walk has a time budget in each turn, 20 to 100 microseconds by the
  pressure on the log and up to 250 when it is late (`src/pacer.rs`, `docs/S2_PACING.md`); a shard has at most
  `--ckpt-window` chunks of 1 MiB on their way, each synced as it is written; and `--ckpt-sync-tokens` bounds how many
  parts do their last sync at once. All `--ckpt-*` flags are there except `--ckpt-io legacy`, which is not offered.
  Order: the log durable up to all a part holds, parts, directory, manifest, `ckpt/`, superblock, and only then the
  older checkpoint goes. An error on the way ends the process, with the older one still in force. With it go the log
  segments below the new start, oldest first, each only if a real segment follows it (AFR-R-48).
- **The next log segment is ready before it is needed**, as in C++: a thread allocates and syncs `spare.tmp`, and the
  sync thread renames it when the segment in use is full. If it is not ready, the sync thread waits for it.
- **A start needs a checkpoint** (rules E, L and N of `docs/RUST_STAGE2_DESIGN.md`). A new space gets its first, empty
  one before its first lease and its first client. Then the manifest says which streams there must be and from where, so
  a lost stream or a lost old segment refuses. A directory without one is refused, unless it proves that its first
  start never finished. A stream the manifest does not list is removed only if its last record of every object agrees
  with what was recovered.
- **Recovered bytes are synced at open** before they count as acknowledged state: after a process crash they may sit
  only in the page cache.
- One engine per data directory: `flock` on the directory itself, as C++ does, so the two exclude each other.
- **Nothing in the WAL is skipped.** An unknown name there, a link or anything else that is not a plain file or directory, a
  spare that holds data without a header, or a whole record of a type or with flags this build does not read
  refuses recovery.
  An unknown name beside the WAL is not looked at, as in C++. A directory with state this build does not honour (an
  operator hold, slot records, later superblock fields) is not served and not written to.
  Within a segment's header block only the 48-byte header is checked, as in C++.
- **IDs come only from lease blocks** (`src/lease.rs`). Each open takes a block from the named authority, a C++
  `snc_witness`, and makes it durable before anything is served (C12). There is no local counter, and a directory that
  minted from one is refused, as in C++ (AD-1). C++ opens a Rust directory and goes on from the same authority.
- `io_fence`, `role` and `history` are written and checked as in C++ (`src/node.rs`). A directory that was a standby's
  does not start as a primary yet.
  `init` refuses a non-empty directory (C13).
- **A refused start changes nothing.** The lease block is taken before the first write, a leftover of an interrupted
  init included. Only a spare that C++ had taken may have got its name by then. (A missing directory is created, empty; init that finds the superblock placement bad undoes itself.)

- **A standby** (`src/replica.rs`, `--standby PORT`, `docs/REPLICATION.md`) of a primary of either engine: each shard takes one link,
  checks the Hello as C++ does, writes the primary's records to its log byte for byte and applies them. It acknowledges
  only what its own disk holds. It takes the stream one atomic group at a time and stops reading while
  `--wal-buffer-budget-bytes` wait for its disk, so its memory is bounded whatever the primary sends (S4-2). Clients get
  `E_STANDBY`. A newer term it takes on: the superblock names it, and every shard has left the older primary, before
  any answers the new one (AFR-R-60).
- **A primary** (`src/sender.rs`, `--replica-of HOST:PORT`) with a standby of either engine: each shard sends its records
  as their flush begins, from memory or, for a standby that comes late, from its log. While an OK stands for both copies,
  `Shard::safe` is the lower of what this disk and the standby hold, and everything that can show a write asks it: answers,
  reads, refusals, lookups, resends, and what one shard tells another (`tests/primary.rs`,
  `tests/test_primary_link.py`). Without witnesses it needs `--replica-timeout-ms 0`, or `--accept-acked-write-loss` to
  go on alone. A checkpoint keeps up to 16 GiB of log for each shard that the standby lacks. A read after a restart
  shows what this node recovered, which the standby may not have yet, as in C++.
- **Seeding** (`src/seed.rs`): `--seed-port P` sends the last checkpoint to a standby that starts without data
  (`--seed-from HOST:PORT`), one at a time. The checkpoint stays until it is sent, and the log from it on until a standby
  is past it, for at most an hour. The superblock is written last, so a directory whose seeding was cut short does not
  start and is not seeded over (`tests/seed.rs`, `tests/test_seed_link.py`).
- **Promotion** (`src/promote.rs`): `PROMOTE` or SIGUSR1. Every shard leaves the old primary, waits until its disk holds
  all it has and every leave that it gave is over, and only then does the superblock name the next term and a fresh lease
  block. Refused, it stays a standby; cut short, it is promoted again after a start (`tests/takeover.rs`,
  `tests/test_standby_link.py`). One thread writes the superblock, so no checkpoint runs beside it. With `--replica-of`
  it then has a standby of its own. Without witnesses nothing tells an old primary that was away, until it asks its
  standby: until then it may serve a stale read, as in C++, and acknowledges nothing that needs both copies.
- **Witnesses** (`--witness`, `src/readiness.rs`, `docs/SYNC_READINESS.md`): a primary gives no client an answer until most
  of them name it. It serves while its standby lets it, or while they hold NOT READY, which keeps them from promoting
  anybody; a write needs both copies in either case. It says READY once every shard's standby holds all, naming the
  NOT READY that this follows. What it asks next is a function without a clock or a socket, tried in every order against
  a model of the rest (`src/readiness/model.rs`, 11 million states; `tests/test_witness_talk.py` for the process).
- **Guarded promotion**: a witness promotes only a standby whose primary has just shown that it lacks nothing and holds the
  same (`proven` of STATUS), and names both ends; `FORCE` leaves the proof out (`docs/SYNC_READINESS.md`).
- **How a node starts** (`src/bin/snc_rs_server/start.rs`, `docs/AFR_RESTART_YIELD_BUILD_PLAN.md`): with witnesses their
  record says who is primary, and without a majority of them nobody starts. A primary asks its standby before it serves,
  and gives way if that holds more or something else (`ha-hold`). `--rejoin` moves this node's data aside and seeds it from
  the other node, only when that is the primary of this very space. `--resume-single-copy TERM` lets a primary serve
  alone. The exit statuses are those of C++, as are their texts (`tests/test_starts.py`).
- **TLS** (`src/tls.rs`, `--tls-dir`, `--cluster-name`, `docs/PORT_AUTHENTICATION_DESIGN.md`): TLS 1.3 with certificates on
  both ends of every port, checked as C++ does it with OpenSSL: the name in the certificate, the role each port takes, one
  protocol name per port, no tickets, no resumption, no early data. Handshakes run on a thread of their own, with C++'s
  limits. CI fails when an advisory is out against a crate in `Cargo.lock`.
- **Reads on a standby** (`--standby-reads MS`): only while its primary acknowledges nothing that it lacks. The primary
  goes on alone only once that leave is over.

Prior art consulted (FACT = primary source read; INF = our inference):
- FACT: RocksDB's WAL recovery modes ([wiki](https://github.com/facebook/rocksdb/wiki/WAL-Recovery-Modes)) choose
  between tolerating a corrupted tail, stopping at the first error, and treating any error as corruption; none can
  tell a torn tail from mid-log damage without extra information. INF: SNC's C4 needs a bound on where a torn write
  can land; the flush cap plus a fresh segment per run gives one without a format change.
- FACT: Protocol-Aware Recovery (Alagappan et al., FAST 2018) and etcd's WAL CRC chain, already summarised in
  `docs/AFR_001_DURABILITY_CONTRACT.md` section 8: telling a crash from corruption at the very end of a log needs
  redundancy (a watermark or a peer). INF: hence the residual below stays UNRESOLVED here, for D-02.

## Assumptions where the contract is open

- A-1. No terms or fencing yet. R2′, R9, D-06 untouched.
- A-2. The WAL v1 format and the spec's version rule are used as built; of the D-06 storage direction only the
  flush frames and the four-slot superblock are adopted, in both engines (AFR-D-02). Changing the format touches `src/wal.rs` and `src/space.rs` only.
- A-3. `fdatasync` on an `O_DIRECT` file is the persistence boundary; FLUSH/FUA are honoured (FM-9 out of scope).
  When the filesystem refuses `O_DIRECT` (tmpfs) the writer falls back to buffered I/O and `Shard::direct_io()` says
  so; the durability contract puts that outside every guarantee.
- A-4. Any write or sync error aborts the process (C7).

## Differences from the C++ engine

Each Rust/C++ disagreement gets one of cody's five classes (2026-12-10): Rust defect, C++ defect, accepted behavioral
difference, specification gap, unresolved. Known C++ defects are not copied into Rust for differential parity.

| # | Difference | Class | State |
|---|---|---|---|
| D-1 | C++ runtime types 1 (sessions) and 2 (slot state): a client create answers `E_BAD_ARGS` or `E_UNKNOWN_OP` there, `E_TYPE_MISMATCH` here | closed | they answer alike (`every_frame_is_answered_as_by_the_cxx_engine`) |
| D-2 | Rust first refused a create without minting; C++ mints first | Rust defect, fixed | spec section 1: the entry shard mints, "a failed create leaves a gap". A refused create answers the null ID (M1, accepted as design direction 2026-12-11, `docs/handoff/PR260_Owner_Decision.md`); C++ answers the null ID too since its M1 fix; the differential test compares both |
| D-3 | `durable` in a reply means "this reply waited for durability" (refusals say false) | specification gap, partly settled | R-U7-5/6: a refusal that waited says true, an opted-out one says whether what it observed was durable; C++ now agrees (U-7 row). Visible on the wire: `snc_rs_server` refusals now carry DURABLE in default mode |
| D-4 | The sync of recovered segments at open | unresolved | Rust only. The end of the log is judged alike (rule C, AFR-R-66; `torn_logs_are_read_alike`) |
| D-6 | `CLUSTER` answered an empty map | closed | a cluster's node answers with the map (`tests/test_cluster_map.py listed`) |
| D-7 | `APPLIED` and `allow_undurable` replies left with their batch, after its commit | closed | they leave at once, as in C++ |
| D-8 | Replies were written with blocking writes, so a client that stopped reading stalled the shard | Rust defect, fixed | `src/conn.rs`, with C++'s bounds (AFR-R-41, AFR-R-43) |
| D-9 | A listener that cannot accept for want of descriptors rests 100 ms; C++ polls it without pause | C++ defect, open | ledger, `docs/RUST_BUILD_PLAN.md` section 5 |
| D-10 | A directory was refused with another number of shards | closed | Rust moves the objects at start, as C++ does (`tests/checkpoint.rs`, `tests/ckpt_kill.rs`) |
| D-12 | A directory without any checkpoint: C++ checkpoints and serves what its log holds; Rust refuses it unless its first start provably never finished (rule N) | accepted behavioral difference | rules E and L are the same in both (`tests/test_missing_log.py`) |
| D-13 | C++ does not go on with a directory whose first start Rust did not finish, nor Rust with C++'s | accepted behavioral difference | nobody was served from it; the engine that began it finishes it |
| D-11 | Stopping never waits for requests between shards; C++ `Engine::stop` can, for ever | C++ defect, open | ledger, `docs/RUST_BUILD_PLAN.md` section 5 |
| D-14 | A received transfer whose source was deleted before a restart stayed on record for good in C++, so that account could never be deleted | C++ defect, corrected | S3-5: in both, the question after a start ends the record if the source is gone (`tests/test_transfer_room.py source`) |
| D-15 | A deposit could fill a balance while a refund to it was under way; in C++ the refund then made it negative | C++ defect, corrected | S3-6: in both, a deposit or credit leaves room for every open refund, else the answer is overflow. In a directory where an older C++ let the balance fill, the refund stays open, a line in the log says so, and a start after a withdrawal pays it (`tests/test_transfer_room.py room, full`) |
| D-16 | Rust sent lookups, deletes, creates, transfers and requests with an expected version 32 to a ring slot, as C++ does only with small `EXEC`, so a stalled shard's asker refused later | closed | each takes a slot of its own, and both refuse the same number (`refused_repeats_and_lookups_are_counted_as_in_the_cxx_engine`) |
| D-19 | A node lets go of the log for a new standby as soon as any standby before had acknowledged that far. In C++ a checkpoint taken while that one is seeded can so remove what it needs next: it is told to reseed again. Rust counts only what the standby that is linked has shown | C++ defect, corrected in PR 916 | nothing is lost, the standby needs another seed (`tests/test_seed_link.py kept`) |
| D-20 | A NOT READY that the primary gave up on can be chosen after its next READY was answered: that READY names an older NOT READY, and the group was still READY. C++ then believes in READY while NOT READY is on record, so nobody is promoted until the standby has been away once more. Rust asks for a new NOT READY first, which makes the late one void | C++ defect, corrected in PR 916 | nothing is lost, only failover is off (`tests/test_witness_talk.py late`; found by `rust/src/readiness/model.rs`) |
| D-22 | A node that asks for the seed of one space takes that of another in C++, if the other end says yes to it. No primary does | C++ defect, corrected in PR 916 | Rust compares the two (`tests/test_seed_link.py fetch`) |
| D-23 | A primary lets a standby serve reads (`--standby-reads`) from its first request on. In C++ one that starts again with less than its primary has acknowledged, after a new seed say, so answers from old data until it has caught up. Rust waits until that link has shown everything from before it came up | C++ defect, corrected in PR 916 | nothing is lost, reads on the standby are old for that time (`tests/test_primary_link.py lends stale`) |
| D-24 | `intake_window_waits` counts in C++ each time a full window stops one emit, in Rust each time a parcel leaves with some left behind | accepted, a count of tries | both are 0 until a window is full and above 0 after (`what_waits_is_shown_as_the_cxx_engine_shows_it`) |
| D-25 | With witnesses, a primary may stop serving for a moment and then go on. In C++ it can so refuse one numbered request with `E_STALE` and run the next of the same connection. The first, sent again, is then answered `E_REPLAYED_OLD`, as one that was decided, though it never ran. Rust asks once for each request whether it may serve, runs nothing more of a session on the connection where it refused one, and closes that | C++ defect, corrected in PR 916 | no confirmed write is lost, but `net_bench` counts such a deposit as made (12 of 8.7 million in a CI run of Rust before the correction) (`tests/test_witness_talk.py lapsed, between`) |
| D-26 | A standby that comes back with less than an earlier one had acknowledged, has every record again and acknowledges them slowly: in C++ its progress counted only above that older point, so after `--replica-timeout-ms` it was taken as down and dialed again from where it is. In Rust each step on the link counts | C++ defect, corrected in PR 921 | nothing is lost (`tests/test_seed_link.py slow`) |
| D-27 | `--rejoin` moves the data directory aside before it looks whether a server runs in it. Started a second time with other ports while the other node is the primary, C++ moved the directory from under the running server, which went on by the old name, now of another directory. Rust takes the directory's lock first and refuses | C++ defect, corrected in PR 921 | an operator's mistake is needed (`tests/test_starts.py rejoin`; found by Codex in PR 911) |
| D-28 | A standby that lost records comes back, and its link ends again before it has as many as an earlier one had acknowledged. While it was away, a checkpoint let go of the log up to that older point, in both engines, so it had to be seeded again. Now what it had shown when its link ended counts | defect in both, corrected in PR 921 | nothing is lost (`tests/test_seed_link.py kept`; found by Codex in PR 916) |
| D-29 | A slot moves from one group to another and back, and a third node adopts only the last map. It compared the owners, saw no move, and took a late credit of the group between: one transfer, credited twice (AFR-R-67) | C++ defect, corrected with this row; Rust starts clusters with the rule | the node must miss a map and a connection must be late (`tests/test_node_link.py`; `experiments/rust_stage5_entry/missed_epoch.py`) |
| D-21 | C++ takes how far a standby's log goes, from its answer to a ping, as an acknowledgement before its disk has shown that the last record is the primary's own: a synchronous write can so be answered before a second node has it | C++ defect, corrected in PR 907 | found by Codex in PR 904; Rust waits for the disk (`tests/test_primary_link.py claimed`) |
| D-30 | A shard whose every slot went to other groups never ends in C++ once it is asked for a new ID, by a create, a numbered create or `OPEN`: it looks for one that it serves, and there is none. The shard is then stuck for all its clients | C++ defect, corrected | Rust has another shard make the object, and if the group has no slot either it answers `E_MOVED` with the map's epoch. A numbered create can be made only where its session is, so it gets `E_NOT_OWNER` while another shard has a slot. `OPEN` always works: a session stays with its shard, whoever has its slot (`tests/test_cluster_map.py none`) |
| D-31 | A placement map whose UUIDs or move ID hold something other than hex digits (`+1`, a blank, `0x`) is read by C++, each as something else than it says | accepted behavioral difference | Rust takes no such map (`both_read_every_map_the_same`); no tool writes one |
| D-32 | C++ goes by a new placement map also when it could not write it, so a start without the control plane goes back to an older one. It reads and writes the map before it holds the directory's lock, so a second start on the directory of a running server can put an older map in place of its newer one. And it takes a `node` or `placement` file that it cannot read, or that is empty, for none | C++ defect, corrected | Rust goes only by a map it kept, reads and writes it under the lock and looks again once it is started, and starts only if the file is there and right, or not there at all (`tests/test_cluster_map.py unkept rival`) |
| U-7 | State-dependent refusals answered from state that may not be durable | C++ defect (fixed in both) | rules accepted as design direction (docs/handoff/U7_Owner_Decision.md). Rust: every reply after the lookup waits for the object's last write unless `allow_undurable` or APPLIED on a mutation (`tests/u7.rs`). C++ fix in PR #268 (merged); the differential test compares both flags on refusals that are not opted out |
| - | The durable flag on `E_NOT_FOUND` depends on timing in C++ | unresolved | not compared by the differential test |

## Server

`snc_rs_server` (`src/bin/snc_rs_server.rs`) serves wire protocol
v0 (`include/snc/wire.h`): `EXEC`, `CREATE`, `DELETE`, `TOPOLOGY`, `CLUSTER`, `OPEN`, `INDEX`. An empty or missing
directory is initialized first. Shard `s` has port `P + s`, WAL stream `s`, a mint lease and the objects whose hash slot
is `s` modulo the number of shards. One thread per shard reads what is ready, executes it or sends it to the owner
(`snc_rs_server/worker.rs`, over the rings below) and answers what is durable; another syncs the shard's WAL. Only `Shard::ready` turns a `Pending` into a reply, so nothing is answered before its commit.
No client can block the shard (`src/conn.rs`): past 1 MiB of unread answers it runs no more of that client's requests,
past 8 MiB it closes the client. Shard threads are pinned to the CPUs the server may use, or to `--cpus`, in turn, and
sleep after 50 µs with nothing to do unless `--spin` is given.

It takes `snc_server`'s command line (`src/bin/snc_rs_server/flags.rs`), for durable shards:

```sh
snc_rs_server --shards N --data-dir DIR --leases HOST:PORT --lease-authority ID [--port P] [--host H] [--admin-port P]
```

- What both servers have is checked alike: same messages, exit 2, nothing written. `--objects`, `--no-mint-local`,
  `--no-keep`, `--sb-placement` and `--space-uuid` are taken too.
- `--pages` is refused by name with exit 3 (no `snc_server` status):
  `snc_rs_server: --pages is not built yet: needs huge pages`. Every `SNC_` variable it reads has its meaning here.
- Without `--data-dir` nothing is written: what is applied counts as durable, and a restart starts empty.
- A directory opens with any number of shards, and only with every stream present. Another number than before gives each
  object to its new owner and takes a checkpoint under the next map epoch before anything is served, as in C++. Then the
  streams without a shard go.
- `--admission legacy` (exit 3) is not offered (RB-4); `s1` is the only mode.
- `--leases` and `--lease-authority` are required, as in C++. Every start takes one block, a lease for each shard, and `leases=` shows it.
- `--cluster` and `--control` (`src/placement.rs`, `src/links.rs`, `snc_rs_server/plane.rs`): the server serves the
  slots its map gives its group, refuses the others with `E_MOVED` and answers `CLUSTER`. It keeps the map in the file
  `placement` and takes a newer one from the control plane every second. It
  goes by a map only once that is written.
- **Moving slots** (`docs/MIGRATION.md`, `docs/MIGRATION_STAGING.md`; driven by `snc_ctl move`). `src/shard/moves.rs` is
  what a shard does: seal, export, stage in turns of `--move-unit-us`, `--move-unit-bytes` and `--move-window-bytes`, and
  serve only what its own record of the move proves (`src/slot.rs`). At the source a seal, which counts the slot,
  and each export are one turn, as in C++ (streaming them is S3 of `docs/MIGRATION_STAGING.md`, not built); C++ walks the
  whole shard for it, this the slot. A slot's objects are in parts of 4,096 on average (`src/table.rs`), and a stage
  lists one part at a time: 0.12 ms at most, with a million objects here or a million gone. `snc_rs_server/moves.rs` answers the `MOVE` requests
  as `tools/migrate.h` does; `tests/test_moves.py` holds both servers to the same answers. `tests/moves.rs` runs three
  groups, two drivers and clients through random steps, losses and crashes (`SNC_WORLDS=N`, `SNC_SEED=N`).
- **A slot that leaves while a node takes over** (the start barrier, `docs/MIGRATION_FAIL_CLOSED.md` 5a). A standby that is
  promoted, or whose directory starts as a primary, asks the control plane for the map decided last and goes by it, or
  does not take over. If a slot is leaving its group, it seals the slot and waits for the disk before it calls itself a
  primary. `tests/test_fail_closed.py` has the single cases; `tests/test_move_failover.py` stops a move after each step
  while a node of either group fails, with either engine and with both in one cluster. `--debug-barrier` holds or ends the
  server there.
- While it is its group's primary, each shard links to every shard of the other groups as in C++ (wire version 2,
  `docs/CROSS_NODE_EXCHANGE_DESIGN.md`; `tests/test_link_bytes.py` holds both to the same bytes). `src/xnode.rs` is the
  protocol as a function without sockets, and `src/xnode/model.rs` runs it against a count of its own through random
  cuts, delays, pauses, restarts and replaced members (`SNC_MODEL_RUNS=N` for more than 1,000 runs).
  `src/node_link.rs` has the sockets. `tests/test_link_transfers.py` and `tests/test_node_link.py` send transfers byte by
  byte; `tests/test_xnode_proc.py` kills and replaces primaries under load, with groups of either engine.
- Admin port (`src/bin/snc_rs_server/admin.rs`): `HEALTH`, `STATUS`, `RESOURCES`, `GAUGES` and `AUDIT` with C++'s keys
  in C++'s order, and its refusals. `HEALTH` and `GAUGES` read what each shard publishes (`gauges.rs`), so a stuck shard
  does not hold them up; the others ask the shards, one request at a time. `AUDIT NAME` writes only inside `--audit-dir`.
  `--debug-admin` adds `DEBUG STALL`, `REPL-PAUSE` and `CATCHUP-STALL`. After `KEEP 1` a
  connection takes one numbered request after another, with C++'s limits (`--no-keep` refuses that). SIGINT and SIGTERM stop the server with exit 0.
- `--rebind-authority OLD:NEW@F` as in C++ (`docs/AFR_AUTHORITY_REFOUND.md` 4.2): only a directory of OLD, only when F is above every
  ObjectID in it (superblock, checkpoint and log), and once done the same flag changes nothing. A standby's
  `lease_authority` file is bound again too.
- `SNC_TRACE=1` writes C++'s lines for long turns and slow admin answers (`docs/TRACING.md`).
- Backup and restore: a copy of a stopped directory starts on either engine, and `docs/BACKUP_RESTORE.md` applies as it stands.

- A refused start says what C++ says, with its exit status: 1 after `snc_server: not started:`, an abort after
  `snc storage:` (a damaged log or node file, an I/O error). `test_server_cli.py` c9 checks
  22 damaged directories on both. The `(errno N)` that ends an abort is whatever each engine's last call left there.

Where it still differs from `snc_server` started the same way:

- A standby that holds other records, its last one shown by the checksum: C++ ends the first half of its line with a stray
  0 (`does not0 (a primary`), Rust does not.
- A transfer to an account that a start did not find is refunded once the standby has what this start recovered, the
  delete included; C++ does not wait for that.
- A connection to the seed port that says nothing is dropped after 1 s; in C++ it holds up every other seed for 60 s.
- A standby whose replication port is taken leaves no new directory behind; C++ leaves an empty one.
- A refused start: Rust reads the log before it takes a lease block, so it leaves the superblock as it was; C++ records a
  fresh block first. Rust also refuses what C++ starts with: a new
  directory that holds anything but `lost+found`, `ha-hold`, and a `spare.tmp` that holds
  data, which may be a renamed segment. With `--io-fence-adopt`, C++ writes `io_fence` before it looks at the rest, so after a
  start that it refuses the flag is not needed again; Rust writes it once nothing stands in the way. A taken client port ends it
  with exit 1, where C++ aborts. A `--data-dir` that is a file is said to be one; C++ says it is in use. A directory
  without `io_fence` and with an unknown entry in `wal/` is refused for the entry, in C++ for the record.
- Rust starts what C++ refuses: a new directory with only an empty `wal/s000`, as a crash in its own init leaves it, and
  its own directory with an empty stream more than it has shards. C++ refuses that in a directory of its own.
- Only `DEBUG STALL` of the debug verbs is there.
- Of the first checkpoint of a new space, `GAUGES` says only that there was one: it is taken before there are shards.
- One thread writes a part, one chunk after another: `--ckpt-window` bounds what waits for it, where C++ has that many
  writes at the disk at once.
- A link to another group is dialed by a thread for that member, so a name that is slow to resolve holds up no shard, as
  it does in C++.
- A seed's request, and a standby's answer to a start, have 1 s and 2 s in all; in C++ every read has that time again.
- `intake_resume_objects` counts the
  accounts that had something open; C++ counts all it looked at. Rust keeps a list of them, so no pass walks all objects,
  and `intake_resume_restarts` stays 0.
- `main_ms` is always 0: the main thread only waits for the stop signal. `adm_half_hw` counts every connection, C++ only
  one whose line did not come at once. `waiter_bytes` includes a forwarded answer's small result.

## Rings between shards

`src/ring` is Stage 1's cross-shard queue. `mesh` gives each shard a port:
one bounded ring to every other shard, a bounded overflow behind each, and the wake-up of a sleeping shard. `Requests`
sits on top and holds the order rules of `docs/AFR_REQUEST_ORDER_DESIGN.md`.

- **Same behavior as C++** (`src/native`, `Shard::send_request`): requests are refused when ring and overflow are full,
  answers never; queued messages go before new ones; messages become visible at the end of the turn, or at `publish`; up
  to 32 small requests travel as one message; a waiting batch goes before a direct request or a lookup's query.
- **Refusals are returned, not answered.** `end_turn` sends everything and then hands back what was refused, so no
  completion can run while a batch is being sent. The defect AFR-R-57 fixed in C++ cannot be written here.
- **Messages own their buffers,** so nothing like `BUF_RETURN` is needed. Counting bytes and prefetching targets are left
  to the shard. Rings are allocated by whoever calls `mesh`; placing them on the receiver's NUMA node is not done or
  measured.
- **Why `unsafe`:** three accesses to a slot, whose invariant heads `spsc.rs`. Two safe versions were measured on a 4-vCPU
  VM (exploratory, medians of 13 runs, two rounds). A lock per slot reached 55-74% of the ring's rate; a lock per queue
  67-68% with one request in flight, 78-91% with 32 or 128, and the same with 8. A lock also lets a descheduled shard
  stall its peer (INF, not measured).
- **Tests:** `tests/ring.rs` (rules, drops, a 4-shard stress run whose sleeps have no timeout, and 60 random scripts run on
  the C++ ring code too, `SNC_CXX_RING=build/ring_script`; the check before a sleep is rewritten there, not C++'s own).
  `rust/loom` runs the same source under [loom](https://github.com/tokio-rs/loom), which tries every interleaving of
  four small runs, stale reads included. Limits: loom does not explore load buffering, and the run with two senders stops
  at three preemptions. It is a separate package with its own lock file: a test tool, never shipped, removable with its
  CI job.

## Witness

`snc_rs_witness` (`src/bin/snc_rs_witness.rs`, `src/witness/`) takes `snc_witness`'s command line and keeps its port,
messages, state file and exit statuses, so either binary can be any member of a group and can take over the other's
state file. Built: ballots and acceptor state (`docs/PAXOS_BALLOTS.md`), first-start and peer-list refusals, the
placement map, mint lease blocks and the authority's identity (`docs/AFR_LEASE_REUSE.md` 7.7), the `--debug 1` hooks
those need, watched pairs with readiness, `SLOT` and promotion (`docs/SYNC_READINESS.md`, `docs/HEALTH_DECOUPLING.md`),
the `SNC_TRACE` lines, and TLS. The C++ witness's limits stay: a state file restored from an older copy is unsafe and not
detected (AFR-R-19), and a linear read costs a write round (AFR-R-31).

Differences from the C++ witness, none in a message between correct processes:

- A host name in `--peers` works. C++ accepts it at start and then never reaches that peer, because `ha::ask` dials
  only address literals (FACT-RUN: alone with `--peers localhost:P` it answers every request `NO no quorum`).
- Numbers in a request are plain decimal. C++ also reads `5x` as 5, `+5` as 5 and `-1` as 2^64 - 1. An `ACCEPT` for
  version 0, which no proposer sends, is a bad request; C++ answers `LATE`. So is `DEBUG SKIP-COMMIT`
  without a number, which C++ reads as 0.
- `--port 70000`, any other flag's number that is not one, and a negative `--poll-ms` or `--failover-ms` stop the
  start. A `SLOT` whose group is no number is a bad request; C++ looks the pair up as if none was given.
- A value learned from a `PREPARE` answered `NO behind` is saved; C++ keeps it in memory until its next save.
- After a `COMMIT` of version 2^64 - 1, which no proposer reaches, the open version stays there; in C++ it wraps to 1.
- The state file has no lines for a machine that holds nothing; C++ writes them for one that a bad request named. Each
  reads the other's file.
- A `leases` body whose number or identity cannot be read is refused (`bad state`): C++ reads what it can of the
  number, and gives the authority a new identity when it finds none. A `next` near 2^64 is `lease space exhausted`; in
  C++ the sum wraps and it grants the block. Neither witness writes such a body.
- A node of a pair is resolved at start, and one that cannot be is refused. C++ accepts a host name there and never
  reaches it, for the reason above.
- A node's report without a readable term is no report; C++ reads it as term 0. Nor does Rust learn a primary whose
  report has no `uuid`; C++ records one with an empty space. A field given twice counts as missing;
  C++ takes the last one.
- A message about a host that cannot be used has other words. The exit status is the same.
- An interrupted write or fsync of the state file is done again, where C++ stops. On a full disk the message names the
  error, where C++ can print `Success`.
- An `ha/N` body that cannot be read is refused (`bad state`).
- A state file that disappears between the start-up check and the read stops the start; C++ would run on empty state.

Tests: `tests/witness.rs` (`SNC_CXX_WITNESS=.../snc_witness cargo test --release --test witness -- --ignored`) gives a
C++ and a Rust acceptor one random schedule with restarts and compares every reply and the state files; puts C++ and
Rust proposers among acceptors in the same random states and compares what they decide; and changes the placement
through mixed groups while witnesses are killed and announcements lost, checking for one value per version and no
stale read. For leases: the same answers from the same states, and in mixed groups under kills no lease granted twice
and one identity. For pairs: readiness and `SLOT` requests decided alike from the same random decisions, and the
highest term. Command lines and state files refused with the same text and status, and the placement requests. `tests/witness_build.sh` makes a build directory in which chosen witnesses are Rust, for the
existing process tests; `.github/workflows/rust-witness.yml` runs them that way. `test_witness_hardening.py` h6 and h7
stop the witness at each step of a save.

## snc_ctl

`snc_rs_ctl` (`src/bin/snc_rs_ctl.rs`, `src/control.rs`) takes `snc_ctl`'s command line and keeps its output, messages and
exit statuses: the placement map, the offline commands on a stopped witness's state file and a stopped node's directory,
and the driver that runs a slot's move. Either tool finishes or aborts a move that the other one began.

Differences from the C++ tool:

- `high-water` on a damaged directory says why and exits 1. C++ says the same and ends by `abort()`.
- The log of a move is written as it goes, and not all at the end.
- `--chunk 5x` is 1; C++ reads 5.

Tests: `tests/ctl_beside.py CXX_BUILD RS_CTL` runs both tools on the same command lines, on whole and damaged files, and
against witnesses and nodes that it plays itself and that fail at random; output, exit status, every request in its order,
and the files written must be the same. `../tests/run_on_engine.py` runs the process tests with this tool, and in the build
directory of `tests/server_build.sh` the two tools take turns.

## Tests

```sh
cargo test --release                       # unit, shard, recovery, crash tests
SNC_CXX_SERVER=/path/to/snc_server cargo test --release --test differential -- --ignored
python3 ../tests/run_on_engine.py ../build target/release/snc_rs_server   # the Python process tests; or cxx
```

- `tests/run_on_engine.py` runs the Python process tests, unchanged, with this server in place of `snc_server`.
  `tests/rust_tests.txt` lists every test that can start `snc_server` and the capabilities it waits for. A listed pass
  that fails is a failure. `--all` also runs the waiting tests: one fails if it passes, meets a refusal its row does
  not name, or fails for another reason than a named refusal or the text its row gives. Most tests stop at the first
  refusal, so the rest of a row's capabilities come from reading the test. A slice that builds a capability moves its
  rows.
- `../tests/test_server_cli.py`: the command line, start, `HEALTH`, `STATUS`, admin port limits and stop, on both
  engines. `the_admin_port_answers_as_the_cxx_engine` in `tests/differential.rs` compares every admin reply.
  `tests/cli.rs`: every flag and variable in the C++ source is taken or refused by name.

- `../tests/test_moves.py asks`: with TLS a slot move asks the witnesses, and they each other, on connections that stay
  (`src/witness/kept.rs`), not with `SNC_HA_KEEP=0`; and the lines `SNC_TRACE=1` writes for a move, both engines.
- `../tests/switch/`: gates 2 and 3 of `docs/RUST_DEFAULT_PLAN.md`. `change.py` has a cluster, a pair or a single node
  change its engine over and back under load, one process at a time, half of the rounds broken off by kills; `hours.py`
  runs one engine for hours, with kills, freezes and new certificates, and compares what its processes use; `disk.py`
  keeps a standby away until the 16 GiB of log are reached. `check.py` judges the clients' logs of the first two;
  `test_check.py` shows that it finds what it must. CI runs the first at every change with two rounds of each shape. The
  hours run on demand: `gh workflow run rust.yml --ref BRANCH -f hours=300`. Three steps of the operator's runbook
  (`docs/REPLICATION.md`) are done by the program, and it says how often: a node goes on with its copy alone, a decided
  promotion is forced, a held copy is cleared.
- `../tests/switch/papers.py`: gate 7. It takes the commands out of the operator documents and runs them with Rust
  programs: README, `CLUSTER.md`, `BACKUP_RESTORE.md`, `REPLICATION.md` (a lost standby), and `ENGINE_CHANGE.md` over and
  back under load. CI also runs the tests of the runbook in `REPLICATION.md` on a directory of Rust programs.
- `../bench/rust_default/`: the harness of gates 5 and 6, for the R640. `speed.py` compares the engines cell by cell by the
  limits of `criteria.json`, which is frozen with its checksum before a run counts; CI runs a few cells with
  `hosted.json`, and every cell on demand. `power.py` cuts the power under load and compares every operation with the
  clients' logs; CI tries it on a disk that fails from one moment to the next (`dm_machine.sh`), and on one that loses
  what it confirmed, which it must find.
- `tests/hostile/`: gate 4, hostile input. Each reader of bytes from a socket or a disk, in the server, the witness and
  `snc_rs_ctl`, gets real input that was changed: with a wrong checksum, with the checksum made right again, cut, doubled,
  out of order. A small model that is not the reader's code says before each input what must come of it, and the state of
  the node is compared with the model's. No input may take longer than 10 s or have a process hold 1 GiB. Every test run
  gives each reader 20,000 inputs (`SNC_INPUTS`, `SNC_SEED`); 10 million on demand:
  `gh workflow run rust.yml --ref BRANCH -f hostile=10000000`. Readers that are private have theirs beside them
  (`src/sender/answers.rs`, `src/wal/range.rs`, `src/bin/snc_rs_ctl/replies.rs`).
- `tests/shard.rs`: acknowledgement rules, every refusal against the C++ engine's statuses, delete and tombstones,
  restart, leases, segment rollover, directory lock.
- `tests/recovery.rs`: a torn last flush (any subset of its blocks, or a block cut at a sector) always recovers a
  prefix of the log, never refuses (~470 cases); damage before the last flush window, in an older segment, a missing
  segment, a bad header all refuse; replay is idempotent in LSN order, and an older record does not overwrite a newer
  version of a live object.
- `tests/crash.rs`: a child process runs Account ops and is SIGKILLed at random points, 12 rounds on one directory;
  every acknowledged create, write and delete survives, and nothing goes beyond what was issued.
- `tests/ckpt_kill.rs` (`--features faults`): a process killed at each step of a first start, and again at each step of the
  start after it; killed, and given an I/O error, at each step of checkpoints under writes. Nothing acknowledged is lost.
- `tests/checkpoint.rs`: checkpoints taken under writes against the state in memory, with the log before them removed; the
  table of design section 3 (what is gone, what must happen); leftover streams, good and bad, with their removal begun;
  which segments a checkpoint deletes, also when the log goes on in new ones meanwhile; spares that C++ had taken.
- `tests/pacing.rs`: how much a step of the walk visits at three budgets and without one; the window and its memory;
  tokens for 6 shards; clients served during a walk, with a copy of the directory taken in its middle; a late checkpoint.
  `src/pacer.rs` runs the traces of `tests/test_s2_pacing.cpp` P1.
- `tests/format_vectors.rs`: one bit flipped at every byte of a checkpoint refuses.
- `tests/differential.rs`: one random sequence (default 3,000 steps: creates with good and bad arguments, reads,
  deposits and withdrawals including overflow and insufficient funds, email changes, deletes, unknown and wrong-kind
  ops, version checks, `APPLIED` and `allow_undurable`) goes to `snc_server --shards 1` and to the Rust shard; every
  reply must match. Both restart and must hold the same objects. Then the Rust reader decodes the C++ engine's WAL
  and must find exactly what the C++ engine recovered. 60 seeds passed locally on the final code.
- `tests/server.rs`: the server binary over TCP: topology, pipelined creates and deposits answered in order with the
  durable flag, refusals, delete, a short frame closes only its connection, and every acknowledged state survives a
  SIGKILL and restart.
- `rust/durability/rs.py` and the `durability` job in `.github/workflows/rust.yml`: `net_bench` against
  `snc_rs_server` under dm-log-writes on a GitHub-hosted VM; at every mark the replayed image must hold every
  acknowledged create and deposit (`bench/durability/snc.py`'s judge), and the negative control must reject.
- `rust/durability/c7.py` (same job, root): a client pipelines deposits while the WAL's storage fails. Each case
  runs unarmed as a control first. Afterwards the storage is restored and the server restarted, and every account
  must hold between its acknowledged and its sent deposits. The 13 cases added for R-0 also run an unarmed control
  first. The cases (R-0 of `docs/RUST_TRANSITION_READINESS.md`)
  are:
  - `eio`, `enospc`, `rollover`: real kernel errors under load at the flush write and at segment creation.
  - `sync`: ext4 `data=journal` lets the write land in the page cache. Then the `error` target makes the flush's sync
    fail, and strace shows the full `pwrite64` followed by the failing `fdatasync` on the same segment.
  - Segment creation at rollover and at the first open (`header-write`, `header-sync`, `dir-sync`, `set-len`,
    `rename`): a test-only failpoint (`--features faults`, `SNC_FAULT=POINT:N`). Rollover
    aborts, and open exits 1 before listening.
  - `recovered-sync`: dm-flakey fails every write and flush and lets reads pass. The `fsync` of a recovered segment
    returns EIO and the server aborts before serving, with the data files unchanged.
  - `read`: the `error` target covers the oldest segment's first record block, with caches dropped. The `read` gets
    EIO, and open exits 1 with an I/O error, not "corrupt", with the data files unchanged.
  Results: `bench/results/rust-r0-20261215/`.
- Mutation check: 11 deliberate bugs (C4 check removed, window 0, early release, no write, no version gate, no lease
  bump, tombstone not awaited, padding skip broken, LSN check off, no directory lock, segment gap accepted) are each
  caught by a test.

Process kills do not lose the page cache, so `tests/crash.rs` cannot catch a missing sync; the dm-log-writes job does.
First run (PR 254, GitHub-hosted VM, loop device with write-back cache, fua 0): 20 of 20 marks kept every
acknowledged create and deposit, the negative control rejected 20 of 20. The same job against a build with
`sync_data()` removed from `Writer::flush` (commit e9733d1, reverted by the next one) failed 20 of 20 marks: 9 images
held no account at all, the other 11 had 407 to 2,776 of 3,000 accounts below their acknowledged balance. So the job
catches a missing sync. (On those images the WAL's block allocation was not yet journaled; a pre-written segment would
not show a missing sync this way.) The C7 run: `eio` (the error target made
ext4 abort its journal, so the WAL write got EROFS), `enospc` and `rollover` all aborted with the right message and
lost nothing acknowledged.

## UNRESOLVED

- U-1. Damage to the newest flush reads as a torn tail and drops the acknowledged records in it (pinned by
  `damage_inside_the_last_flush_window_reads_as_a_torn_tail`), as in C++. An older lost flush is refused by its frames.
  Neither engine notices that the newest segments were deleted or moved out of `wal/`, or that the newest one was cut to
  exactly its header block or to nothing (C++ does if a spare names a later segment). It starts with what the older ones
  hold, or empty if there were none, and gives the lost LSNs out again. Run on both real servers: with the newest of 3
  segments gone, both start with 40 of 60 acknowledged objects. A renamed one is refused. The rest needs a second copy or
  a durable watermark (AFR-D-02 residual).
- U-2. Closed on a VM loop device only (above). Still open: a real device's write cache and power-loss protection.
- U-3. Exploratory measurements only (`bench/results/rust-slice2-20261210/`, not counted, not a language property):
  disk-bound rows are within noise; where the sync is not the limit the C++ engine did 3-19% more ops/s (its WAL
  pipelines flushes, this loop is lock step); recovery per record 3-7% slower on the hosted VM. Counted comparisons
  wait for the Rust/C++ comparison plan.
- U-4. Each open makes a new 64 MiB segment; zero-filled segments commit 1.4-3x faster at 4 KiB on both VMs
  but cost 32-164 ms each to prepare (not adopted). They are allocated, but not written, before use.
- U-5. Settled by lease blocks: every open takes a new block above everything the directory used, and refuses one that
  holds an ID already in the log (`tests/lease_blocks.rs`, `tests/lease_reuse.rs`). What is left is the authority's own
  limit: a witness majority restored from old state can give a block twice (AFR-R-19).
- U-6. The R-0 cases above reach their C7 paths with a fault: sync after a successful write, the six segment-creation
  steps at rollover and open, the sync of recovered segments, and a recovery read. The segment-creation steps are reached by
  failpoints, not by device faults. A flush whose write failed part way can leave records that recovery then finds
  (seen with ENOSPC: 103 unacknowledged deposits recovered, and 1 after a failed sync). They were never acknowledged,
  so this is within C7, but a client cannot tell them from lost ones.
- U-8 (fixed, PR 654). A crash in the middle of `init` leaves init to run again (`tests/init_crash.rs`).
  Builds before PR 743 made a `lock` file first; a directory with only that is now refused. Delete it.
- U-9 (fixed). `snc_rs_server`'s accept loop retried at once on a persistent accept error (EMFILE), spinning a core.
- U-7 (fixed in Rust). Refusals and request errors were answered at once from state that may not be durable yet.
  Example: balance 100 durable, `withdraw 100` logged but not durable, `withdraw 50` refused for insufficient
  funds, crash loses the first withdraw: the client saw a refusal no durable history explains. Now `execute` and
  `delete` hold every reply produced after the lookup, whatever its status, until the object's last write (or its
  tombstone's) is durable (R-U7-1), unless the request set `allow_undurable` or is a mutation or delete at APPLIED
  (R-U7-5). Admission goes before the lookup (M-U7). Contract: `docs/U7_REFUSAL_DURABILITY.md`; the C++ engine
  has the same rule since PR 268. UNRESOLVED: an `EXEC` naming the create or delete op id (or
  an unknown op) at APPLIED is treated as not a mutation, so its error waits; the contract does not decide it.

`replay` is idempotent only in LSN order: a delete forgets the object. That holds with checkpoints, because all images of
a stream are installed before its log, and no image is newer than a delete that the log from the start LSN on holds.

## Next slices

`docs/RUST_BUILD_PLAN.md`, section 4.
