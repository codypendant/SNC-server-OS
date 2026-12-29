# Rust Stage 2: design

**Status: PROPOSED, revision 3.** It answers Codex's HOLDs at `e88e4ba6` and `6807c194` (section 8). For Codex and
Duet, then cody for the items that change something accepted (section 7). cody gave the go for Stage 2 on 2026-12-28
(`docs/handoff/RUST_Build_Owner_Decision.md`) with one condition: the two entry questions are settled before any engine
code. This document answers them and lays out the four slices. It contains no engine code.

**In short.** (1) Rust's extra 2 MiB check refuses healthy logs of C++ after a crash. Rule C replaces it: it refuses
none of them and still finds the damage. (2) A checkpoint already says which log each stream must have, so a lost stream
can be told from a reclaimed one, without a format change. (3) New finding: a C++ node that dies while its shard count
is lowered may not start again with any shard count.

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
missing in the first five rows. The last two rows are controls in which the acknowledged flush is damaged as well, so a
start loses acknowledged data without a word.

| What reached the disk of the second flush | Cases | C++, and Rust without the check | Rust today | Rust with rule C |
|---|---|---|---|---|
| all, or nothing | 2 | starts | starts | starts |
| all but one block | 60 | starts | **33 refused** | starts |
| the first part | 60 | starts | starts | starts |
| only the last part | 60 | starts | **60 refused** | starts |
| random blocks | 60 | starts | **60 refused** | starts |
| control: random blocks, first flush damaged | 30 | 24 refused, **6 start** | 30 refused | 30 refused |
| control: the same without the second flush's frames | 30 | **30 start** | 30 refused | 30 refused |

Without the check, Rust gave recovery the same records as C++ in every case: same order, same contents (a hash over LSN,
type, ID, version, schema and payload). In some cases it counts one torn tail where C++ counts none (C++ stops at a zero
block without counting). Slice A makes that count equal.

**What the check gives today.** It notices any loss that is followed, more than 2 MiB further on, by a valid record,
in Rust's own logs too. Revision 2 said less than that. Simply removing it would lose this.

**Its replacement, rule C.** Both frames of a flush carry its first and last LSN and the segment's random nonce. When
the log ends inside a flush whose closing frame is there, look behind the block in which that frame ends. **If any byte
there is not zero, refuse:** a later flush had begun, so this one was complete, and records of it are missing. No size
is involved. It rests on three things that hold in both engines (READ): one flush in flight per stream, each flush
begins in a new block right behind the last one, and a segment is all zero before it is written and never reused.

**Duet proposed the first form of this** (its check K, review at `6807c194`): refuse if a valid *record* after the end
has an LSN above the last one of the flush that covers the end. I reproduced its result: no healthy log refused, all
damage found. Then I broke it. Records carry no nonce, so a client can put a complete, valid record with a high LSN into
a field, for example the 64-byte e-mail address of an account. RUN, the same images with such payloads:

| Healthy images, payloads that hold a valid record | Cases | Check K | Rule C |
|---|---|---|---|
| all but one block | 60 | **60 refused** | starts |
| only the last part | 60 | **60 refused** | starts |
| random blocks | 60 | **38 refused** | starts |
| both controls, first flush damaged | 60 | 60 refused | 60 refused |

With K, a client could so keep a node from starting after a power cut. Today's Rust check has the same weakness. Rule C
reads no record there. The nonce never leaves the node, so a client cannot make a frame either. On the log of a real C++
server (Duet's probes `p1` and `p2`, my run: largest flush 1.3 MiB) rule C and K gave the same results: 122 healthy
tears start, and 30 of 30 controls with the later flush's frames gone refuse. In Duet's run the largest flush was 15.7
MiB; I did not get one above 2 MiB from the server.

**Second part, added with slice A (2026-12-28).** An independent review of PR 834 (a separate Claude session, not Duet) found a loss that the rule above does
not see: damage in the last bytes of an acknowledged flush (its closing frame or the padding behind it), followed by one
flush of a single block. The log then ends exactly where that flush begins, and its *opening* frame is taken for the
closing one. **So refuse also if two frames that cover the end are left behind it.** A torn flush never leaves both there:
reading had passed the opening one. RUN, one bit flipped before the last flush of 20,000 logs: the old check lost
acknowledged records silently in 3,735, rule C in 1,858, with this part 0. Of 30,000 healthy torn logs it refused none.

**What rule C misses:** the closing frame of the damaged flush is gone too, or nothing at all of a later flush reached
the disk, or the damage reaches the last flush's opening frame; that looks like a tear. Then one copy holds no evidence
(D02-2, D02-3).

**Proposed (S2-1).** Replace the 2 MiB check by rule C in Rust's recovery. Rust's own 2 MiB flush limit stays. C++ is
silent in the 36 control cases today, so S2-3 brings rule C to C++ too. The code of the experiment is
`experiments/rust_stage2_entry/closing_frame.patch`.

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
The rule accepted all 60 directories. In 55 of them the log no longer began at LSN 1.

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
again, and only from a source confirmed to be the group's authority. Both cases need a test.

**Mixed use.** If C++ itself dies in the gap above and the directory is then started with Rust, Rust refuses it.
Starting it once with C++ cures that, and S2-3 removes the case.

**Added with slice B: the log must also reach what the checkpoint holds**, which is everything before its start and the
newest change in any of its images. The rule above looks at names, and while an older segment is still there it accepts
a log whose records end before `start_lsn`: the two newest gone, or one damaged bit in the flush that crosses the start.
The independent review of slice B started such a directory with 80 of 140 acknowledged objects. With a log that ends
just before `start_lsn`, Duet's review found images newer than the log: they answered nobody until enough new writes had
come, kept the server from stopping, and new records took their LSNs (F2). A checkpoint counts only once the log is
durable up to all of that, so an earlier end proves a loss: refuse. For the images this costs a healthy C++ directory
nothing: C++ syncs a part only once its log holds every change in it, and its restart clears the LSNs it recovered. Only
a standby promoted before it had caught up with its seed could differ (Stage 4). For what was before the start, in C++
the wait covers only the records that images hold, not a delete that nobody was told of yet. S2-3 therefore has to
extend that wait along with the rule. Until then Rust refuses a healthy C++ directory after a crash in which such a
delete was still unwritten when the whole checkpoint was already done. RUN by the second reviewer, with deletes sent
just before a kill: 5 of 5 with `--group-commit-us 3000000`, 19 of 25 at 30 ms with a trickle of deletes, 0 of 49 at 10
ms, and 0 of 85 at the default of 50 µs. A log disk slower than the checkpoint could do the same (INF). In the 24 cases
followed up, starting once with C++ cured it and lost nothing acknowledged. But C++ also starts, silently, when the
records are really lost. So use that cure only if C++ was killed during or just after a checkpoint and no log file is
missing or was touched; otherwise restore or reseed.

**Limits.** Only the newest segments gone, while an older one still covers `start_lsn`: one copy holds nothing that
shows it. This stays open under D02-2 and D02-3, and a test states it (S2-5). Damage inside a preallocated segment that
is caught or missed by frames is unchanged. Stage 2 never writes into a used segment again, so Codex's caveat on
pre-written segments does not arise. A later design that reuses them must repeat the no-sync control, and
replace rule C: it refuses a torn log if the segment holds old bytes behind it.

**As built in C++ (S2-3).** The same rules, with these additions. (1) A standby's seed is its primary's checkpoint. Its
images can be newer than all of the log that came with it, so the start that seeds a standby is the only one not judged by
them. That start ends with a checkpoint of the standby's own, which replaces the seed, before the standby answers
anyone or can be promoted. Every later start is judged without exception, a promoted standby's too. It costs one more
checkpoint per seeding. A standby killed between the seed's superblock and that checkpoint is refused, with the advice
to seed it again, if the images are newer than its log; it was never in sync, so nothing acknowledged is lost. A node
that an older build seeded can be refused later too; see "Upgrade". Rust needs the same checkpoint with Stage 4. (An earlier
version excused every log that begins exactly at `start_lsn`. An ordinary primary's log looks like that too, until its
next segment; Codex and Duet found this.) (2) A checkpoint now waits until the
log is durable up to `start_lsn` - 1, not only up to its newest image, so a delete nobody was told of yet no longer
makes a healthy directory look short. (3) A seed makes every stream's empty first segment before its superblock. (4) A
start that finds no checkpoint takes one before it serves. Rule N stays Rust's own. (5) A node that does not sync its log
(`wal_sync` off, tests only) is not checked for how far the log reaches.

**Upgrade.** Stop the old build cleanly first. The new one can refuse a directory that an older C++ build left when it was
killed. What to do depends on the message:

- **"has no segment"** (it died in the gap of "Where rule E alone would be wrong"). If no log file is missing or was
  touched, one clean start and stop of the old build cures it.
- **"the checkpoint was taken with the log up to"**: it died during a checkpoint with an unwritten delete, or an older
  build seeded this node and it had not caught up, which a clean stop does not change. If no log file is missing or was
  touched, let the old build take one checkpoint (`--checkpoint-s 1`, until it reports one), then stop it. **Do not reseed
  a node that has been promoted:** it can hold the only copy.
- **"is not one of the checkpoint's"**: two changes of the shard count were cut short, with deletes in between. **Do not
  start the old build:** it can bring deleted objects back (RUN by the second reviewer: 16 of 57 states). The new build
  is right to refuse. Restore or reseed.
- **A standby whose seeding was cut short** is seeded again.

RUN (`experiments/rust_stage2_entry/upgrade_cxx.py`), the old build killed after every step: of 136 directories left by
a start and by changes from 2 to 4 and 4 to 2 shards, 11 were refused, all with the first message, and the cure worked
for each; the others started with all accounts. So did the directories of 25 kills under writes with a checkpoint every
second. Of 16 cut seeds that had a superblock, 11 had no log yet and were refused with the advice to seed again.
Of 12 standbys seeded by the old build under writes and killed before they got more log, half of them promoted first, 11 were
refused with the second message. A start and stop of the old build did not cure them, one checkpoint did, all 11.

### No checkpoint at all: rule N

A missing checkpoint does not mean an empty space. Rust builds of Stage 1 answered writes without ever taking one, and
with such a directory a lost stream and a smaller `--shards` could turn a loss into a "successful" migration (Codex).
So Rust must never take its first checkpoint over a log it cannot judge. Two rules:

1. **Rust's first start takes the checkpoint before the lease.** Its superblock writes are, each synced before the next:
   generation 1 (no checkpoint, no lease) in slot 1 of `superblock.a`, then of `superblock.b`; the empty first segments
   and the empty checkpoint 1; generation 2 (names checkpoint 1, no lease) in slot 0 of `a`, then of `b`; generation 3
   (the first lease block). Only then clients. C++ takes the lease first. The bytes of each structure are the same, only
   the order differs. **Tested with slice B:** the process killed at each of the 63 steps, then a real C++ server on what
   is left. C++ starts from 27 of these states and refuses 36: those without a complete superblock and those with
   generation 1 alone, because it wants all four copies before a first lease block (AD-2). In every one of them nobody was
   served, and starting Rust again finishes the first start. So a first start that was cut short is finished by the engine
   that began it, on both sides.
2. **Without a checkpoint, Rust starts only on proof that its first start never got further.** The proof is read from the
   bytes as they are, before anything is written or repaired, and needs all of these:
   - the newest valid copy is generation 1, without a checkpoint and without a lease. One valid copy is enough;
   - **slot 0 of `superblock.b` is all zero**, as it was allocated. This slot is the last write of generation 2, and every
     later step waits for it. If it was never written, no lease was taken and no client was served;
   - no stream holds a record, and both superblock files have their full size.

**Added with slice B: generation 2 as the newest copy.** It names checkpoint 1 and has no lease, and a crash can leave it
in one file only. The proof is then that slot 1 of `superblock.b` still holds a valid generation 1: generation 3, the
first with a lease, is written there last, and clients wait for it. Without that proof Rust refuses. Limit: generation 3
goes unnoticed if its synced write to `b` was lost, so that generation 1 is back there, **and** its copy in `a` is
damaged.

Then the normal repair (crash design rule 4) copies generation 1 to the file that lacks it, and the first start goes on
under the same generation. The repair writes only slot 1, so a crash inside it leaves the proof as it was. Without the
proof Rust refuses and writes nothing.

| Directory without a checkpoint on record | Slot 0 of `b` | Rust |
|---|---|---|
| killed before the first copy | zero | no valid copy: init runs again, by today's rule |
| killed after the first copy, or again during its repair | zero | repairs, goes on |
| killed anywhere up to the write of generation 2, or while its copy in `a` is being written | zero | goes on; a torn copy in `a` is overwritten |
| only generation 1 is left, because both copies of generation 2 were lost | not zero | refuses |
| only generation 1 is left, but generation 3 or later was written | cannot occur: generation 3 overwrites slot 1 | |
| Stage 1 build, with data or without, intact or with a stream missing, any `--shards` | not zero, and a lease | refuses |
| C++ directory whose first start was cut short (below) | not zero, or a lease | refuses |

Limit: if both copies of generation 2 were lost **and** the one in `b` reads as zeros, the loss is not seen. That takes
two faults on two places that are at least 4 MiB apart, one of them of a special kind.

**C++ can serve without any checkpoint.** RUN, 3 of 3: its first start is cut short after the superblock and before the
checkpoint. The next start is no longer "fresh", takes no checkpoint, and serves: 40 accounts acknowledged, none on
record. With `wal/s001` then gone, `--shards 1` starts with 20 of 40 lost. So a C++ directory without a checkpoint may
hold data, and Rust must not guess. It refuses and names the cure: start C++ with `--checkpoint-s` until a checkpoint is
taken. S2-3 adds one condition to C++: a primary's start that finds no checkpoint on record takes one before it serves.
What was lost before that moment stays unknowable there.

**No import of Stage 1 directories is offered.** They come only from tests of an engine that nobody runs with real data
(INF: Rust was never the default). For such a directory nothing on disk shows whether a stream is missing at its end, so
no import could promise that it is complete. If one is ever needed, C++ opens them as today and can take a checkpoint,
with that same unknown.

## 4. Found on the way: a change of the shard count, cut short

RUN, 3 of 3. A C++ directory written with 2 shards is started with another count, and the process dies during that
start.

| Cut short | Then with 1 | with 2 | with 4 |
|---|---|---|---|
| 2 to 1, after the new checkpoint counts, before the old stream is gone | **refuses** | **refuses** | **refuses** |
| the same, after the leftover `wal/s001` is removed by hand | starts, 0 lost | | |
| 2 to 4, after the new streams exist, before the new checkpoint | starts, 0 lost | **refuses** | starts, 0 lost |

The messages are `WAL stream without a shard under an unchanged slot map` and `WAL missing records before ... s001/...`.

Duet stopped C++ at every unlink, rename and rmdir of four changes (2 to 1, 2 to 4, 4 to 2, 4 to 1; its probe `p4`, 136
states). In 89 of them C++ refuses at least one count, and in 62, all of them decreases, it refuses all three. The
window of a decrease runs from the superblock write to the last `rmdir`. For the increase, 15 of 32 states refuse the
old count. No state lost an acknowledged account, rule E accepted all 136, and after the unlisted streams were removed
C++ started with every count in all 89.

So no data is lost, but after a decrease the node can stay down until someone removes the right directory by hand. C++
also ignores errors while it removes the stream (READ).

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
   state. A create or update: the object is present with the same version or a higher one. (First built with "and the
   same bytes". That refuses a healthy directory: C++ forgets a settled transfer without a record or a new version, so
   a checkpoint may hold other bytes than the last record. Found by the independent review of the C++ part. So an equal
   version does not show equal bytes. The checkpoint's copy is the one that stays, also over a leftover of a history that
   split, AFR-R-33: `stranger` in `tests/test_missing_log.py`.)
   A delete: the object is absent. IDs are never reused, so an object that is present after its delete is a
   contradiction and refuses.
3. **Only when every leftover has passed, remove them**, oldest segment first, with a directory sync after each removal,
   then the directory, then a sync of `wal/`. A failed removal or sync ends the start.
4. Only then does this start open its own streams, change the shard count, or serve. (As built, the superblock with the new
   lease is written between steps 2 and 3, so that the checkpoint the removal relies on is surely named on disk.)

A crash inside step 3 leaves a suffix of one leftover and whole other ones, which the next start checks again. The syncs
make this hold after a power cut too. C++ syncs only once per stream today, so a power cut there can leave a gap (READ).
Rule L then refuses and keeps the files, and an operator decides.

The removal by hand above shows that such a directory can be recovered. It does not test this algorithm. The tests of
slices B and D do.

**As built in slice D.** Between the superblock with the new lease and the new checkpoint, a change makes only the new
streams' directories and empty segments, and a new history ID, as C++ does. The objects' LSNs are cleared, as C++ clears
them at every start: an object may leave the stream that logged it, and a checkpoint that kept such a number would look
newer than its own log. Before the new checkpoint, the streams that will go lose the segments the old one covers, and an
error there ends the start. An object may have left such a stream in an earlier change and been deleted since; its
delete is then in another stream, and rule L could not tell that the old record means nothing. An independent review
found this: with the removal of covered segments cut short once, a delete, and a decrease cut short, Rust refused every
number of shards. The old streams go only once the new checkpoint is in force, in the order of rule L. So a start cut
short at any step leaves the old checkpoint with new streams that hold nothing, or the new checkpoint with leftovers it
covers, and Rust then starts with any number. C++ can still refuse such a directory, as in the table above, until it
gets rule L (S2-4); one start with Rust cures that, except in the case above, so S2-4 also has to bring C++ this order.

Rules E and L together say one thing: **the manifest decides which streams exist and where each begins.** Without a
manifest, rule N accepts only a first start that provably never finished.

**As built in C++ (S2-4):** the same checks, and the same order: the streams that will go lose their covered segments
before the new checkpoint, and an error while a stream is removed ends the start. One guard is C++'s own. Its scan
accepts an all-zero newest file under any name, where Rust's asks for the LSN at which the log ends. So C++ deletes a
segment here only if a later real one begins at or before the start, or the whole log ends there. Without it, a stray
file named exactly like the start LSN and a kill lost acknowledged objects (a case Duet named, RUN). `tests/test_missing_log.py`
runs one set of cases on both servers: each lost file of section 3, a start and two changes of the shard count killed
after every step, leftover streams that hold old transfers (made by C++ only) or do not belong, and stray files.

## 5. Slices and their tests

Each slice is one pull request. All four touch reading or writing of the disk format, so each needs Codex and Duet.

| Slice | Builds | Shown by, on both engines where a server can show it |
|---|---|---|
| **A. Atomic groups** | groups written whole and read whole; a cut-off group dropped, its LSNs not given out again; the `history` file as C++ writes it (#266); rule C in place of the distance check; equal torn-tail counts | the torn images of section 2 as a test, with plain and with forged payloads; every cut of a group; C++ logs with groups read by Rust and the reverse, compared record by record |
| **B. Checkpoints and recovery** | part, manifest, superblock switch, removal of the old checkpoint; load and replay; type catalog; rules E, N and L; gap-free replacement of the first segment; both superblock copies present before a first lease block, except where rule N's proof stands and repairs them first | a kill at each write step; the table of section 3 with the expected result per engine; a kill at each step of the first start, and again inside the repair, then a start; a lone generation 1 after both copies of generation 2 are damaged: refused, every byte unchanged; a real Stage 1 directory, intact and with its last stream missing, with the same and with fewer shards: refused, unchanged; each engine opens the other's checkpointed directory to the same objects; a damaged byte in each field of part and manifest refuses |
| **C. Reclaim, spares, pacing** | segment deletion only behind a real successor (#415); spares (#565, #572), adopting a named one; the paced walk, write window, sync tokens, gauges and all `--ckpt-*` flags | the C++ checkpoint tests through the server; `dm-log-writes` repeated, with a build that skips the sync as control; latency under a checkpoint, both engines on one machine, reported and not a gate |
| **D. Change of shard count** | redistribution under the next slot-map epoch, then a checkpoint before anything is written or served (closes X-8 for Rust); clean-up of old streams | 1, 2 and 4 shards in both directions, both engines in turn, both keep minting and no ID repeats; a kill at each step, then a start with the old and with the new count. Rule L: clean-up cut short twice; a leftover whose last record is a delete while the checkpoint has the object; a gap; a good leftover followed by a bad one: each of these three refuses and removes nothing. An incomplete group at a leftover's end is ignored |

**Slice C is two pull requests:** the segments first (deletion, spares), then pacing with its flags and gauges. As
built, Rust renames a spare before it writes its header, as it does for every new segment. The name is durable before
the header, and the header before any record. A crash before the header write leaves an all-zero newest segment, which
both engines accept. A crash during it leaves that or the whole header: its 48 bytes lie in one sector, which a disk is
taken to write whole (a torn one would be refused). C++ writes the header first, and Rust gives such a spare its name at the next start. Rust syncs the directory
after each deleted segment: a power cut then leaves no gap, which rule L would refuse if the stream is ever a leftover.
The walk, its pacing and the tokens are C++'s; one thread writes a shard's part, so the window bounds what waits for it
and not how many writes the disk has at once. Latency on both engines: `experiments/rust_ckpt_latency/`.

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
| The newest superblock copy is lost, and the older one has no checkpoint | **Broken by Codex** in revision 2, which asked for two copies and so refused a healthy crash. Now the never-written slot of `b` is the proof, read before any repair |
| Rule L, with the clean-up cut short twice | **Broken by Codex** for power cuts: the order of removal is not the order on disk. Answered by a sync after each removal |
| Removing the 2 MiB check hides a loss | **Right** (Duet): it did more than revision 2 said. Answered by rule C |
| A client's data that looks like a log record | **Broke check K** and today's check (RUN). Rule C looks at no record |
| Rule C on a healthy log | 0 of 484 torn images refused, half of them with forged payloads, and 0 of 122 from a real server (RUN) |
| The rule was computed by a script, not by an engine | true. Slice B repeats the whole table through the Rust server |

**Not run:** power loss, a replicated pair, several machines, the R640. The kills are process kills.

## 7. Questions

Codex and Duet: please answer yes, no or defer for each. Items marked *cody* change something accepted, or change C++.

| # | Question | Recommendation |
|---|---|---|
| **S2-1** *cody* | Replace Rust's 2 MiB distance check by rule C? D02-1 was accepted with the distance check kept as an extra | **Yes.** The old check refuses healthy C++ logs after a crash. Rule C refuses none and found all 60 damaged ones |
| **S2-2** | Rules E and N, with the gap-free replacement, in Rust? | **Yes** |
| **S2-3** *cody* | Rules C and E and the gap-free replacement in C++, as its own pull request, with the seed change of section 3, the test with directories of older seeds, and the shared test? C++ also takes a checkpoint at a start that finds none. Rule N itself is for Rust only | **Yes.** C++ starts without 40 to 80 of 120 acknowledged accounts today, and both engines should have one rule |
| **S2-4** *cody* | Rule L in Rust, and in C++ in the same pull request as S2-3? | **Yes.** The node cannot start otherwise |
| **S2-5** | Keep "only the newest segments gone" as a stated limit with a test, for D02-2 and D02-3? | **Yes** |
| **S2-6** | Write the long XXH3-64 ourselves instead of adding a library? | **Yes** |
| **S2-7** *cody* | Added with slice A. After the zeros that fill up a block, go on reading only if the next block begins with a frame of this segment, in both engines, in the pull request of S2-3? (AFR-R-66) | **Yes.** Each flush begins with such a frame. Without this, a client's data can be read as a log record after a tear inside a block. Accepted by cody on 2026-12-29 with Duet's four conditions (`handoff/RUST_Build_Owner_Decision.md`) |

Rust work did not wait for the C++ pull request. That one brings the shared test `tests/test_missing_log.py`, and both
engines pass it alike.

## 8. Answers to the reviews

**Codex at `e88e4ba6`, HOLD** (comment 8163279848). S2-1 yes, S2-2 to S2-4 deferred, S2-5 yes, S2-6 yes.

| Point | Answer |
|---|---|
| No checkpoint does not mean nothing was acknowledged | Right. Rule N, and no import |
| How a leftover is read when its beginning is gone; a delete alone proves nothing; check all before removing any; removal order is not durable order | Right. Rule L is now written out step by step |
| Directory sync before the manifest is relied on | Written out in sections 3 and 5 |
| Rule E is only a presence check | Stated; every check of today stays |
| The experiment compared only counts | It now compares contents and order: no difference in 272 cases. Slice A compares record by record |
| Directories seeded by older builds | Section 3: refused with the advice to seed again; tested in both forms before S2-3 merges |
| XXH3 vectors: empty, short, middle, long, block limits, several blocks | Accepted for slice B |

**Codex at `6807c194`, HOLD on rule N only** (comment 8163426843). S2-1 yes, with the six lost detections accepted
openly; S2-2 deferred for this point; S2-3 to S2-6 yes.

| Point | Answer |
|---|---|
| Rule N refuses a healthy crash after the first superblock copy; repairing first would destroy the evidence | Right. The evidence is now one place that only a finished generation 2 can have written, read before any repair. Tests for the first-copy crash, a crash during its repair, and a lone older copy |
| Seed again only from a confirmed source | Added in section 3 |

While testing this I found that my own statement about C++ was wrong: a C++ first start that was cut short does not
"finish later", it serves without a checkpoint. Section 3 now says so, and S2-3 covers it.

**Duet at `6807c194`, HOLD** (its branch, `ff6d1c13`, `REVIEW_PR827_6807c194.md`). S2-1 yes if check K replaces the
distance check; S2-2 yes to rule E, rule N deferred; S2-3 yes, with the seed tests before that merge; S2-4 to S2-6 yes.

| Point | Answer |
|---|---|
| Rule N | As for Codex above |
| Check K instead of the distance check | The idea is right and adopted. K itself can be made to refuse a healthy log by a client's data, so rule C takes its place |
| AFR-R-65 is wider: more states, and an increase too | Right. Section 4 and the register row now say so |
| The distance check catches more than the text said | Right. Section 2 is corrected |
| S1-2 in the owner record | The record now says how the split over `config.mint_local` was put to cody |
| Tests with seeds of older builds before S2-3 merges | Kept as a condition in S2-3 |

**Changed since both reviewed, please look at it first:** rule C in section 2, rule N in section 3, and in S2-3 rule C
and the checkpoint of a C++ start that finds none.
