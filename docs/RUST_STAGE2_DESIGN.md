# Rust Stage 2: design

**Status: PROPOSED, revision 2.** It answers Codex's HOLD at `e88e4ba6` (comment 8163279848; section 8). For Codex and
Duet, then cody for the items that change something accepted (section 7). cody gave the go for Stage 2 on 2026-12-28
(`docs/handoff/RUST_Build_Owner_Decision.md`) with one condition: the two entry questions are settled before any engine
code. This document answers them and lays out the four slices. It contains no engine code.

**In short.** (1) Rust's extra 2 MiB check refuses healthy logs of C++, so recovery should use exactly C++'s rule. (2)
A checkpoint already says which log each stream must have, so a lost stream can be told from a reclaimed one, without
a format change. (3) New finding: a C++ node whose shard count is lowered, and which dies during the clean-up, cannot
start again with any shard count.

Labels: RUN = I ran it. READ = read in the source at main `9531eca7`. INF = follows from the two.

## 1. What Stage 2 builds

Atomic groups, checkpoints and recovery from them, log reclaim with spares and pacing, and a change of the shard count.
140 rows of the behavior list belong to it (13 partial, 127 not built). The bytes stay those of C++ (RB-3):
[CHECKPOINT.md](formats/CHECKPOINT.md), [WAL.md](formats/WAL.md), [SUPERBLOCK.md](formats/SUPERBLOCK.md). The rules
CC-1 to CC-5 of [CORE_CONTRACTS.md](CORE_CONTRACTS.md) 13A stay as they are.

## 2. Entry question 1: a C++ flush larger than 2 MiB

Rust writes at most 2 MiB in one flush. C++ writes its whole buffer, about 30 MiB under the default budget (READ). Both
engines find lost flushes by the same rule: a frame of this segment that starts above the end of the log proves that
acknowledged records are missing (D02-1). Rust has a second check: a valid record more than 2 MiB past the end refuses.
After a crash during a larger C++ flush, that second check is wrong.

RUN (`torn_flush.py`): one acknowledged flush, then one of 4.89 MiB, torn in the ways below. Nothing acknowledged is
missing in the first six rows.

| What reached the disk of the second flush | Cases | C++ | Rust today | Rust without the check |
|---|---|---|---|---|
| all, or nothing | 2 | starts | starts | starts |
| all but one block | 60 | starts | **33 refused** | starts |
| the first part | 60 | starts | starts | starts |
| only the last part | 60 | starts | **60 refused** | starts |
| random blocks | 60 | starts | **60 refused** | starts |
| control: also damage in the first, acknowledged flush | 30 | 24 refused, 6 start | 30 refused | 24 refused, 6 start |

Without the check, Rust gave recovery the same records as C++ in every case: same order, same contents (a hash over
LSN, type, ID, version, schema and payload). In 103 cases it counts one torn tail where C++
counts none (C++ stops at a zero block without counting). Slice A makes that count equal.

**What the check gives up.** The last row. In 6 of 30 cases acknowledged data was damaged, every later frame was lost
too, and only the distance check noticed. With a second flush under 2 MiB the check would not have noticed either. C++
is silent there today; it is the known limit of one copy (D02-2, D02-3).

**Proposed (S2-1).** Remove the check from Rust's recovery. Rust's own 2 MiB flush limit stays, and so does the
invariant both engines rest on: one flush in flight per stream.

## 3. Entry question 2: reclaimed, or lost?

After a checkpoint the oldest segments are deleted on purpose. So "the first segment does not begin at LSN 1" stops
being a sign of loss, and AFR-R-64 would grow. But the checkpoint knows better (READ): its manifest lists every stream
with the LSN from which its log is replayed, and reclaim deletes a segment only if the next one, a real segment, begins
at or before that LSN.

**Rule E (S2-2).** With a checkpoint, each stream that its manifest lists must have a segment beginning at or before the
stream's `start_lsn`. If not, refuse and name the stream. The number of streams comes from the manifest, not from
`--shards`. The rule looks at names only and is an extra condition. Every check of today stays: header, stream, space,
the header's LSN against the name, continuity between segments, and the end-of-log rule.

RUN (`missing_log.py`), C++ server, 120 acknowledged accounts, the rule computed from the files:

| Gone | C++ today | Rule E |
|---|---|---|
| nothing; also with 4 shards | starts, 0 lost | starts |
| every segment of one stream | **starts, 40 lost** | refuses |
| one stream's directory; also with `--shards 1` | **starts, 40 lost** | refuses |
| `wal/` | **starts, 80 lost** | refuses |
| one stream's two newest, with the start LSN in them | **starts, 40 lost** | refuses |
| the segment with the start LSN | refuses | refuses |
| only the newest segment | **starts, 20 lost** | **starts** |

RUN, false alarms: 60 random kills under writes, a checkpoint every second, the shard count changing among 1, 2 and 4.
The rule accepted all 60 directories. In 51 of them the log no longer began at LSN 1.

**Where rule E alone would be wrong.** At each start C++ removes an unused newest segment and creates it again under the
same name. A crash between the two leaves a healthy stream without any segment (RUN: C++ starts from it with 0 of 20
lost, and rule E refuses). So the writer must never leave that gap:

1. prepare `spare.tmp`: sized, all zero, synced;
2. rename it over the old name and sync the directory;
3. write and sync the header; only then write records.

The sync of step 2 comes before the first checkpoint of this start is written, so no superblock ever relies on a name
that is not yet durable. Every state in between is one that both engines accept today: a leftover spare, or a newest
segment that is all zero (RUN: C++ starts from it with 0 lost, and rule E accepts it). No new file name or format is
needed. A `spare.tmp` that already had a header would be wrong here: C++ refuses a spare that names an existing segment
(READ).

**Seeded standbys (Stage 4 for Rust, S2-3 for C++).** A standby that has just been seeded has a checkpoint and no log.
A new seed must create the empty first segments before it writes the superblock. A directory seeded by an older build
that died before its first segments existed looks exactly like a loss, so rule E refuses it with the advice to seed it
again. That is safe, because its primary holds the data. Both cases need a test.

**Mixed use.** If C++ itself dies in the gap above and the directory is then started with Rust, Rust refuses it.
Starting it once with C++ cures that, and S2-3 removes the case.

**Limits.** Only the newest segments gone, while an older one still covers `start_lsn`: one copy holds nothing that
shows it. This stays open under D02-2 and D02-3, and a test states it (S2-5). Damage inside a preallocated segment that
is caught or missed by frames is unchanged. Stage 2 never writes into a used segment again, so Codex's caveat on
pre-written segments does not arise. A later design that reuses them must repeat the no-sync control.

### No checkpoint at all: rule N

A missing checkpoint does not mean an empty space. Rust builds of Stage 1 answered writes without ever taking one, and
with such a directory a lost stream and a smaller `--shards` could turn a loss into a "successful" migration (Codex).
So Rust must never take its first checkpoint over a log it cannot judge. Two rules:

1. **Rust's first start takes the checkpoint before the lease.** Superblock copies without checkpoint and lease; the
   empty first segments; the empty checkpoint 1; the superblock that names it; only then a lease block, and only then
   clients. C++ takes the lease first. The bytes are the same, only their order differs. Slice B tests that C++ starts
   from each state in between.
2. **Without a checkpoint, Rust starts only if nothing can have been acknowledged:** both superblock copies are valid,
   neither has ever held a lease (no ID can have been minted), and no stream holds a record. Otherwise it refuses,
   writes nothing, and says why.

| Directory without a checkpoint | Rust |
|---|---|
| Rust's own first start, killed at any step | starts; it is still the first start |
| Stage 1 build, with data or without, intact or with a stream missing, any `--shards` | refuses: it held a lease |
| C++'s first start, killed after its lease and before its checkpoint | refuses, though nothing is lost: start it once with C++, or clear it |

**No import of Stage 1 directories is offered.** They come only from tests of an engine that nobody runs with real data
(INF: Rust was never the default). For such a directory nothing on disk shows whether a stream is missing at its end, so
no import could promise that it is complete. If one is ever needed, C++ opens them as today, with that same unknown.

## 4. Found on the way: a lowered shard count, cut short

RUN, 3 of 3. A C++ directory written with 2 shards is started with `--shards 1`. The process dies after the new
checkpoint counts, while the old stream is being removed. After that:

| Start with | Result |
|---|---|
| 1 shard | refuses: `WAL stream without a shard under an unchanged slot map` |
| 2 or 4 shards | refuses: `WAL missing records before ... s001/...` |
| 1 shard, after the leftover `wal/s001` is removed by hand | starts, 0 of 120 lost |

No data is lost, but the node cannot start until someone removes the right directory by hand. The step from many shards
to few has this window at every use. C++ also ignores errors while it removes the stream (READ).

**Rule L (S2-4).** With a checkpoint, a stream that its manifest does not list is a leftover: either the start that took
the checkpoint had read all of it, or a later start with more shards created it and died before its own checkpoint,
having served nobody. Rule L does not trust this. It checks it, and refuses and removes nothing when a check fails.
After the listed streams are loaded and before anything else is written:

1. **Read every leftover, changing nothing.** The first surviving segment may begin at any LSN, because older ones may
   already be gone. From there all normal checks apply: header, stream, space, LSN equal to the name, no gap between
   segments, the end-of-log rule. An incomplete group at the end is dropped, as in any recovery. A surviving segment
   never begins inside a group, because a group never spans segments. An empty directory, or only an all-zero newest
   segment, holds nothing.
2. **Compare the last record of each object**, the one with the highest version over all leftovers, with the loaded
   state. A create or update: the object is present with a higher version, or with the same version and the same bytes.
   A delete: the object is absent. IDs are never reused, so an object that is present after its delete is a
   contradiction and refuses.
3. **Only when every leftover has passed, remove them**, oldest segment first, with a directory sync after each removal,
   then the directory, then a sync of `wal/`. A failed removal or sync ends the start.
4. Only then does this start open its own streams, change the shard count, or serve.

A crash inside step 3 leaves a suffix of one leftover and whole other ones, which the next start checks again. The syncs
make this hold after a power cut too. C++ syncs only once per stream today, so a power cut there can leave a gap (READ).
Rule L then refuses and keeps the files, and an operator decides.

The removal by hand above shows that such a directory can be recovered. It does not test this algorithm. The tests of
slices B and D do.

Rules E and L together say one thing: **the manifest decides which streams exist and where each begins.** Without a
manifest, rule N accepts only a space that never gave out an ID.

## 5. Slices and their tests

Each slice is one pull request. All four touch reading or writing of the disk format, so each needs Codex and Duet.

| Slice | Builds | Shown by, on both engines where a server can show it |
|---|---|---|
| **A. Atomic groups** | groups written whole and read whole; a cut-off group dropped, its LSNs not given out again; the `history` file as C++ writes it (#266); the end-of-log rule of section 2; equal torn-tail counts | the torn images of section 2 as a test; every cut of a group; C++ logs with groups read by Rust and the reverse, compared record by record |
| **B. Checkpoints and recovery** | part, manifest, superblock switch, removal of the old checkpoint; load and replay; type catalog; rules E, N and L; gap-free replacement of the first segment; both superblock copies present before a first lease block | a kill at each write step; the table of section 3 with the expected result per engine; a kill at each step of the first start, then a start; a real Stage 1 directory, intact and with its last stream missing, with the same and with fewer shards: refused, unchanged; each engine opens the other's checkpointed directory to the same objects; a damaged byte in each field of part and manifest refuses |
| **C. Reclaim, spares, pacing** | segment deletion only behind a real successor (#415); spares (#565, #572), adopting a named one; the paced walk, write window, sync tokens, gauges and all `--ckpt-*` flags | the C++ checkpoint tests through the server; `dm-log-writes` repeated, with a build that skips the sync as control; latency under a checkpoint, both engines on one machine, reported and not a gate |
| **D. Change of shard count** | redistribution under the next slot-map epoch, then a checkpoint before anything is written or served (closes X-8 for Rust); clean-up of old streams | 1, 2 and 4 shards in both directions, both engines in turn, both keep minting and no ID repeats; a kill at each step, then a start with the old and with the new count. Rule L: clean-up cut short twice; a leftover whose last record is a delete while the checkpoint has the object; a gap; a good leftover followed by a bad one: each of these three refuses and removes nothing. An incomplete group at a leftover's end is ignored |

**Order inside B (CC-5).** Parts synced after the log is durable to their highest LSN; the checkpoint's directory
synced; manifest to a temporary name, synced, renamed; that directory and `ckpt/` synced; superblock; only then
deletions. The kill tests cover each arrow.

**Digest.** Parts carry an XXH3-64 digest. Rust has the 16-byte case for slots. I propose to write the long case
ourselves, in safe Rust and checked against the C library over all lengths around its block limits, and to report its
speed. No outside library is needed.

**Two ledger items.** X-7 (a checkpoint's highest LSN is too low for a later truncation rule) has no effect today,
because no truncation exists and the number is not on disk. It stays open. The check that a segment's header LSN equals
its name: Rust has it already and keeps it. I did not reproduce harm from its absence in C++.

## 6. Attempts to break this

| Attack | Result |
|---|---|
| Rule E on a healthy reclaimed log | 60 of 60 accepted (RUN) |
| Rule E and a crash inside a start | **Broke the first version.** Answered by the replacement order in section 3 |
| Rule E and a new standby | **Broke it on paper** (READ). Answered by the seed creating its first segments; must be tested in Stage 4, and in C++ before S2-3 merges |
| `--shards` smaller than the log, to hide a lost stream | refused: the manifest gives the number (RUN) |
| Fall back to the older superblock copy, whose checkpoint is deleted | both engines refuse for want of the manifest (READ); unchanged |
| Rule L deletes something acknowledged | it checks the last record of every object in every leftover first, and removes nothing on any doubt |
| No checkpoint, read as an empty space | **Broken by Codex.** Answered by rule N |
| The newest superblock copy is lost, and the older one has no checkpoint | rule N wants both copies |
| Rule L, with the clean-up cut short twice | **Broken by Codex** for power cuts: the order of removal is not the order on disk. Answered by a sync after each removal |
| Removing the 2 MiB check hides a Rust defect | it hides the 6 of 30 cases of section 2, which C++ does not see either |
| The rule was computed by a script, not by an engine | true. Slice B repeats the whole table through the Rust server |

**Not run:** power loss, a replicated pair, several machines, the R640. The kills are process kills.

## 7. Questions

Codex and Duet: please answer yes, no or defer for each. Items marked *cody* change something accepted, or change C++.

| # | Question | Recommendation |
|---|---|---|
| **S2-1** *cody* | Remove Rust's 2 MiB distance check from recovery? D02-1 was accepted with this check kept as an extra | **Yes.** It refuses healthy C++ logs after a crash |
| **S2-2** | Rules E and N, with the gap-free replacement, in Rust? | **Yes** |
| **S2-3** *cody* | The same two in C++, as its own pull request, with the seed change of section 3, the test with directories of older seeds, and the shared test? Rule N is for Rust only | **Yes.** C++ starts without 40 to 80 of 120 acknowledged accounts today, and both engines should have one rule |
| **S2-4** *cody* | Rule L in Rust, and in C++ in the same pull request as S2-3? | **Yes.** The node cannot start otherwise |
| **S2-5** | Keep "only the newest segments gone" as a stated limit with a test, for D02-2 and D02-3? | **Yes** |
| **S2-6** | Write the long XXH3-64 ourselves instead of adding a library? | **Yes** |

Rust work does not wait for the C++ pull request. Until that one is merged, the shared test expects today's result of
C++ and names it as a known difference.

## 8. Answers to the reviews

**Codex at `e88e4ba6`, HOLD.** S2-1 yes, S2-2 to S2-4 deferred, S2-5 yes, S2-6 yes.

| Point | Answer |
|---|---|
| No checkpoint does not mean nothing was acknowledged | Right. Rule N, and no import |
| How a leftover is read when its beginning is gone; a delete alone proves nothing; check all before removing any; removal order is not durable order | Right. Rule L is now written out step by step |
| Directory sync before the manifest is relied on | Written out in sections 3 and 5 |
| Rule E is only a presence check | Stated; every check of today stays |
| The experiment compared only counts | It now compares contents and order: no difference in 272 cases. Slice A compares record by record |
| Directories seeded by older builds | Section 3: refused with the advice to seed again; tested in both forms before S2-3 merges |
| XXH3 vectors: empty, short, middle, long, block limits, several blocks | Accepted for slice B |
