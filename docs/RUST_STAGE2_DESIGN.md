# Rust Stage 2: design

**Status: PROPOSED.** For Codex and Duet, then cody for the items that change something accepted (section 7). cody gave
the go for Stage 2 on 2026-12-28 (`docs/handoff/RUST_Build_Owner_Decision.md`) with one condition: the two entry
questions are settled before any engine code. This document answers them and lays out the four slices. It contains no
engine code.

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

Without the check, Rust kept the same records as C++ in every case. In 103 cases it counts one torn tail where C++
counts none (C++ stops at a zero block without counting). Slice A makes that count equal.

**What the check gives up.** The last row. In 6 of 30 cases acknowledged data was damaged, every later frame was lost
too, and only the distance check noticed. With a second flush under 2 MiB the check would not have noticed either. C++ is
silent there today; it is the known limit of one copy (D02-2, D02-3).

**Proposed (S2-1).** Remove the check from Rust's recovery. Rust's own 2 MiB flush limit stays, and so does the
invariant both engines rest on: one flush in flight per stream.

## 3. Entry question 2: reclaimed, or lost?

After a checkpoint the oldest segments are deleted on purpose. So "the first segment does not begin at LSN 1" stops being
a sign of loss, and AFR-R-64 would grow. But the checkpoint knows better (READ): its manifest lists every stream with
the LSN from which its log is replayed, and reclaim deletes a segment only if the next one, a real segment, begins at or
before that LSN.

**Rule E (S2-2).** With a checkpoint, each stream that its manifest lists must have a segment beginning at or before the
stream's `start_lsn`. If not, refuse and name the stream. The number of streams comes from the manifest, not from
`--shards`.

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

Every state in between is one that both engines accept today: a leftover spare, or a newest segment that is all zero
(RUN: C++ starts from it with 0 lost, and rule E accepts it). No new file name or format is needed. A `spare.tmp` that
already had a header would be wrong here: C++ refuses a spare that names an existing segment (READ).

**Two more places need care, both later than Stage 2 for Rust.** A standby that has just been seeded has a checkpoint and
no log. The seed must create the empty first segments before it writes the superblock (Stage 4). And if C++ itself dies
in the gap above and the directory is then started with Rust, Rust refuses it. Starting it once with C++ cures that, and
S2-3 removes the case.

**Limits.** Only the newest segments gone, while an older one still covers `start_lsn`: one copy holds nothing that shows
it. This stays open under D02-2 and D02-3, and a test states it (S2-5). A new space has no checkpoint until its first
start is complete, and it has acknowledged nothing before that; Rust keeps today's rule there. Damage inside a
preallocated segment that is caught or missed by frames is unchanged. Stage 2 never writes into a used segment again, so
Codex's caveat on pre-written segments does not arise. A later design that reuses them must repeat the no-sync control.

## 4. Found on the way: a lowered shard count, cut short

RUN, 3 of 3. A C++ directory written with 2 shards is started with `--shards 1`. The process dies after the new checkpoint
counts, while the old stream is being removed. After that:

| Start with | Result |
|---|---|
| 1 shard | refuses: `WAL stream without a shard under an unchanged slot map` |
| 2 or 4 shards | refuses: `WAL missing records before ... s001/...` |
| 1 shard, after the leftover `wal/s001` is removed by hand | starts, 0 of 120 lost |

No data is lost, but the node cannot start until someone removes the right directory by hand. The step from many shards
to few has this window at every use. C++ also ignores errors while it removes the stream (READ).

**Rule L (S2-4).** With a checkpoint, a stream that its manifest does not list is a leftover. Its checkpoint was taken
before anything else was served, so the checkpoint covers all of it. Recovery reads the leftover and checks that: the last
record of each object is a delete, or the loaded object has at least that version. Then it removes the
stream and syncs, before it serves. If a record is not covered, it refuses and removes nothing. A failed removal ends the
start.

Rules E and L together say one thing: **the manifest decides which streams exist and where each begins.**

## 5. Slices and their tests

Each slice is one pull request. All four touch reading or writing of the disk format, so each needs Codex and Duet.

| Slice | Builds | Shown by, on both engines where a server can show it |
|---|---|---|
| **A. Atomic groups** | groups written whole and read whole; a cut-off group dropped, its LSNs not given out again; the `history` file as C++ writes it (#266); the end-of-log rule of section 2; equal torn-tail counts | the torn images of section 2 as a test; every cut of a group; C++ logs with groups read by Rust and the reverse |
| **B. Checkpoints and recovery** | part, manifest, superblock switch, removal of the old checkpoint; load and replay; type catalog; rules E and L; gap-free replacement of the first segment; both superblock copies present before a first lease block | a kill at each write step; the table of section 3 with the expected result per engine; each engine opens the other's checkpointed directory to the same objects; a damaged byte in each field of part and manifest refuses |
| **C. Reclaim, spares, pacing** | segment deletion only behind a real successor (#415); spares (#565, #572), adopting a named one; the paced walk, write window, sync tokens, gauges and all `--ckpt-*` flags | the C++ checkpoint tests through the server; `dm-log-writes` repeated, with a build that skips the sync as control; latency under a checkpoint, both engines on one machine, reported and not a gate |
| **D. Change of shard count** | redistribution under the next slot-map epoch, then a checkpoint before anything is written or served (closes X-8 for Rust); clean-up of old streams | 1, 2 and 4 shards in both directions, both engines in turn, both keep minting and no ID repeats; a kill at each step, then a start with the old and with the new count |

**Order inside B (CC-5).** Parts synced after the log is durable to their highest LSN; directory synced; manifest to a
temporary name, synced, renamed; superblock; only then deletions. The kill tests cover each arrow.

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
| Rule L deletes something acknowledged | it checks every record first. A shard count raised, cut short, then set back leaves streams without acknowledged records (INF); slice D tests this |
| Rule L, with the clean-up cut short twice | the leftover shrinks from its oldest segment, so the last record of each object remains until the end (READ for C++, which deletes in ascending order; slice D does the same) |
| Removing the 2 MiB check hides a Rust defect | it hides the 6 of 30 cases of section 2, which C++ does not see either |
| The rule was computed by a script, not by an engine | true. Slice B repeats the whole table through the Rust server |

**Not run:** power loss, a replicated pair, several machines, the R640. The kills are process kills.

## 7. Questions

Codex and Duet: please answer yes, no or defer for each. Items marked *cody* change something accepted, or change C++.

| # | Question | Recommendation |
|---|---|---|
| **S2-1** *cody* | Remove Rust's 2 MiB distance check from recovery? D02-1 was accepted with this check kept as an extra | **Yes.** It refuses healthy C++ logs after a crash |
| **S2-2** | Rule E, with the gap-free replacement, in Rust? | **Yes** |
| **S2-3** *cody* | The same two in C++, as its own pull request, with the seed change of section 3 and the shared test? | **Yes.** C++ starts without 40 to 80 of 120 acknowledged accounts today, and both engines should have one rule |
| **S2-4** *cody* | Rule L in Rust, and in C++ in the same pull request as S2-3? | **Yes.** The node cannot start otherwise |
| **S2-5** | Keep "only the newest segments gone" as a stated limit with a test, for D02-2 and D02-3? | **Yes** |
| **S2-6** | Write the long XXH3-64 ourselves instead of adding a library? | **Yes** |

Rust work does not wait for the C++ pull request. Until that one is merged, the shared test expects today's result of C++
and names it as a known difference.
