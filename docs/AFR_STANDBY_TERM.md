# A standby of an older term is reported READY but can never be promoted (AFR-R-60)

Status: **BUILT** in PRs 739 and 748 on cody's build go (`docs/handoff/AFR_R60_Build_Go.md`). Sections 1 to 5 describe
the build before the fix. Design revision 3 (after Codex's HOLDs at `458d91e5` and `c8b37f29`: promotion
order, the highest term in the engine and the witness, a safer workaround). No contract is changed. The owner decisions are in section 8.
Found while attacking PR 721 (2026-12-27); that change does not cause it.

Labels: FACT-RUN (ran it here), FACT-SRC (read in this repository), FACT-EXT (another project's primary source),
INF (inferred), UNRESOLVED. Runs: C++ Release build of main `b550718`, real processes, one cloud container, 2 shards per
node, sync pair, three witnesses. Scripts and outputs: `experiments/afr_standby_term/`.

## 1. Summary

A failed primary that returns with plain `--standby`, on its own directory or on a cleared one without `--seed-from`,
keeps the term stored in its directory. The new primary is one term ahead. The standby accepts the link, catches up and
acknowledges writes, and the witnesses record READY. But it discards every proof the primary sends, because the proof
names the newer term. The primary then says `achievable=ha`, and when it dies nobody is promoted.

- **With witnesses this fails safe.** No acknowledged write was lost in any run, and the old primary serves them all
  once it is started again. What is lost is the failover, and nothing says so before it is needed, except
  `proven=0` and the older `term` in the standby's own STATUS.
- **Without witnesses it is a split brain.** The standby promotes itself to its stored term + 1, which is the term the
  other primary already has. Fencing compares terms, so neither fences the other, and **both acknowledge writes**.
- **It is not intended.** The per-frame term check is; the missing step is that a standby never takes on the term of the
  primary it follows. The accepted rule R4 and AFR-G-32 already require that step (section 4).

## 2. Evidence

Each case: 10 acknowledged deposits, failover from node 0 (term 0) to node 1 (term 1), node 0 returns, the witnesses
record READY, one more acknowledged deposit, then node 1 is killed. `--failover-ms` is 1 s; the script waits 10 s.

| Case | How the failed node returns | Standby's STATUS under READY | After the kill | Runs |
|---|---|---|---|---|
| `plain` | own directory, `--standby` | `term=0 proven=0` | never promoted | 3 of 3 |
| `quick` | as `plain`, at once, before the witnesses promote node 1 | `term=0 proven=0` | never promoted | 3 of 3 |
| `usual` | two failovers; node 1 returns with its usual command line, which has `--standby` | `term=1 proven=0`, primary at 2 | never promoted | 3 of 3 |
| `cleared` | cleared directory, `--standby --space-uuid`, no `--seed-from` | `term=0 proven=0` | never promoted | 3 of 3 |
| `seeded` (control) | cleared directory, `--standby --seed-from` | `term=1 proven=1` | promoted in about 1 s, every balance right | 3 of 3 |
| `rejoin` (control) | usual command line with `--rejoin` | `term=1 proven=1` | promoted, every balance right | 3 of 3 |
| `workaround` | as `plain`, then stopped, cleared and seeded before the kill | `term=1 proven=1` | promoted, every balance right | 3 of 3 |

In every failing run the witnesses' record stays (term, node 1, not degraded). Node 1, started again, serves every
acknowledged balance. `PROMOTE FORCE` is no way out: at the standby's term + 1 it answers `OK` and the node then logs
`promote refused: the witnesses do not name this node primary at term 1`; at any other term the admin port answers `NO`.

**Without `--witness`** (`--accept-acked-write-loss`): node 0 returns and catches up, node 1 is stopped (SIGSTOP),
`PROMOTE` is sent to node 0, node 1 continues.

| Case | Node 0 | Node 1 | A deposit sent to each | Runs |
|---|---|---|---|---|
| `no_witness` (own directory) | primary, term 1 | primary, term 1 | **both answer OK** | 3 of 3 |
| `no_witness_seeded` (control) | primary, term 2 | fenced, term 1 | node 0 OK, node 1 refuses (`E_STANDBY`) | 3 of 3 |

That mode already accepts loss (AFR-R-10, AFR-R-11, AFR-R-13), but the fencing of a primary that can reach its
replacement works in the control and does not work here.

## 3. Root cause, by running it

A diagnostic build (`diag.patch`, never to be merged) logs what the standby does with each proof, and can change one
thing at a time. Each 3 of 3:

| Case | The one change | Result |
|---|---|---|
| `plain` | none | `proof frame: term 1 lsn 21, here: term 0 durable 21 -> dropped`, on both shards: the position is right, only the term differs |
| `term_only` | before the return, the superblock's `term` is set to 1; the data is untouched | proofs taken, `proven=1`, promoted, every balance right |
| `relaxed` | the standby also takes a proof of a newer term | `proven=1`, still never promoted: the witnesses propose only a standby at the record's term |
| `relaxed_2` | the witnesses also propose a standby of an older term | the witnesses decide term 2 for node 0, node 0 is at term 0 and refuses, nobody serves. **Worse:** the record now names a node that cannot execute it, at more than one term ahead, which the runbook (step 5) calls unsupported |

So the stored term is the cause and it is sufficient: `term_only` changes nothing else. Relaxing the checks is wrong.
(Before running `relaxed` I predicted that it alone would produce the decided, unexecuted promotion. It does not.)

FACT-SRC, main `b550718`:

- `replication.cpp` `Receiver::admit` refuses only `h.term < cfg_.term`. A newer term is admitted and forgotten.
- `Receiver::poll` takes a proof only if its term equals `cfg_.term`; `Shard::repl_summary` compares the same way.
- `cfg_.term` is `sb_.term` when the process starts. A standby's stored term changes only by a seed (`seed.cpp`) or its
  own promotion (`engine.cpp`).
- `snc_witness.cpp` proposes only a standby with `proven=1`, and only if its term is the record's.
- The primary reports READY from its own view. `HelloAck` does not carry the standby's term, so it cannot know.

## 4. Intended or not

**The checks are intended.** R1 (`AFR_001_R2_AND_SINGLE_COPY.md` P6a) wants proof "from a primary of its current term",
and `tests/test_lease_wire.cpp` `test_proof_frames` asserts that a newer primary "is admitted, but its proof is not this
standby's".

**The result is not.** No document describes a standby that follows a newer primary and stays at its old term:

- `SYNC_READINESS.md` 3, item 2: READY needs a link "to the standby of this term. A standby of an older term refuses the
  handshake". The code admits it.
- `AFR_001_SAFETY_ANALYSIS.md` R4 (part of D-01, conditionally accepted 2026-11-16): "A member that learns `t' > T_i`
  persists `t'` before anything else." The standby does not. AFR-G-32 is the same rule for a node that served, and is
  recorded VIOLATED.
- `AFR_RESTART_YIELD_BUILD_PLAN.md` S1: the proof is cleared "at process start and on a term change". A standby's term
  never changes while it runs, so the second half has no code behind it.

**AFR-R-56 did not introduce it** (FACT-SRC): at `ae44aa3` (2026-12-25, before S1) the witness already refused a standby
whose term is not the record's, and the standby already forgot a newer term. R1 made it visible as `proven=0`.

**It is on documented paths.** `REPLICATION.md` says a node started with `--standby` that was promoted and failed comes
back as a standby with its old data (`usual`), and the conflict-hold runbook starts a cleared standby without
`--seed-from` (`cleared`, once the group's term is above 0).

The register had no row for this. AFR-R-12 is the nearest: a fenced *primary* that forgets the newer term.

## 5. Prior art

FACT-EXT, ideas only; read through a page summary, so the wording should be checked before it is relied on.

- **Raft** ([course slides](https://www.cs.princeton.edu/courses/archive/fall22/cos418/docs/L13-raft.pdf)): every message
  carries the sender's term; a receiver that is behind updates its own term, then processes the message.
- **Kudu** ([consensus.txt](https://apache.googlesource.com/kudu/+/refs/tags/1.8.0/src/kudu/consensus/consensus.txt)): a
  replica that sees a higher term updates its own, and the term is durable before it answers.
- **Viewstamped Replication Revisited**
  ([paper](https://www.cs.princeton.edu/courses/archive/fall19/cos418/papers/vr-revisited.pdf)): a replica that is behind
  does not process messages of a newer view; it first transfers state and moves to that view.

All three move the follower to the leader's term, before (Raft, Kudu) or with (VR) the data. None leaves it behind.

## 6. Options

| Option | What it does | Verdict |
|---|---|---|
| **A1. Adopt the term at the handshake** | A standby that would admit a Hello with a newer term first makes that term durable in its superblock, then answers | **Recommended.** It is R4. Covers every case of section 2, both modes |
| A2. Adopt it with the proof | The standby adopts the term once every shard holds a proof of it | Not recommended. Until then the standby still follows a primary whose term it has not recorded, and an async pair, which sends no proof, keeps the split brain of `no_witness` (INF) |
| A3. Adopt it at start from the witnesses' record | One superblock write before the engine starts, no concurrency | Smaller, but not enough: in `quick` the node is already running when the term changes, and `no_witness` has no record |
| B. Refuse a newer primary, as `SYNC_READINESS.md` says | The operator must seed | Safe, but a full copy after every failover, for a standby whose data is already right (`term_only`) |
| C. The primary withholds READY | It would have to know the standby's term | A wire change, and the group stays NOT READY for good |
| D. Relax the checks | | **Rejected**, section 3 |
| E. Documents only | Always return a node with `--rejoin`, or cleared and with `--seed-from` | The workaround until a fix is built (ST-3) |

### 6.1 A1 in detail

1. **Where.** In `Receiver::admit`, after every existing check has passed (space, shard count, slot map, history, lease
   authority) and before the answer. A Hello that is refused for any reason changes nothing (AFR-G-05).
2. **What.** `sb_.term = h.term`, a new generation, `commit_superblock_`. Then every shard's receiver and the term
   `snc_server` reports use it. The proof starts empty at the new term. The standby becomes promotable only through the
   normal proof, so adopting a term never makes a copy eligible by itself.
3. **Once per node.** All shards' links arrive separately. The first one adopts; the others find the term already equal.
4. **Links of the older term.** When the term rises, each shard drops a link that was admitted at a lower one, and takes
   no more records, pings or proofs from it.
5. **Not on a shard thread.** A checkpoint holds `seed_->mu` while it waits for a task on every shard
   (`engine.cpp` `checkpoint`), and holds `control_mu_` for its whole length. A shard that blocked on either could
   deadlock the node. So the shard leaves the Hello pending and a control thread commits under the lock order `snc.h`
   states; the primary redials if the wait outlasts the handshake deadline. A standby's checkpoint can therefore delay
   the link by its length (INF, to be measured in the slice).
6. **Against a promotion.** The guard checks the term, the proof and the record first (`snc_server.cpp`, the SIGUSR1
   handler) and only then calls `eng.promote()`, which takes `control_mu_` and computes `sb_.term + 1` itself. That is
   harmless today, because nothing else changes a standby's term. With A1 an adoption could run in between, and the node
   would execute a term nobody authorized. So:
   - the authorized term `t` is passed into `promote`. Under `control_mu_`, before any side effect, it requires a node
     that is still a standby at exactly `t - 1`, and refuses otherwise. `PROMOTE FORCE` takes the same check. Without
     witnesses, `t` is the term the operator's request saw plus one;
   - the proof is checked again there, since an adoption clears it (FORCE waives the proof, not the term);
   - an adoption that gets the lock after a promotion is discarded, and every pending Hello is judged again against the
     committed term.
7. **A failed superblock write** stops the node, as every other one does.

8. **The highest term.** `Shard::repl_summary` calls a shard proven when `proven_ == term + 1`, and `proven_` starts at
   0. At term 2^64 - 1 the sum wraps to 0, so an empty proof counts as one, and the next promotion wraps to term 0
   (FACT-SRC; not run). A seed can already copy such a term today; A1 would add a second way in. The rule: 2^64 - 1 is
   not a valid term, and it is refused at each place that could write it:
   - **the witness proposal, first.** The witnesses decide before any node acts, and `snc_witness.cpp` sets
     `want.term = base.term + 1` with no bound. A refusal by the engine alone would leave a decided promotion that no
     node can execute. So the proposal refuses when `base.term + 1` is not a valid term, and the record keeps its
     primary and term;
   - the engine: a standby does not adopt it from a Hello or a seed (the link is refused, nothing is written), a promotion
     into it is refused before any side effect, and a start on a superblock that holds it is refused.

   *Upgrade assumption.* Any one witness can propose, so the bound holds only once every witness runs the new build. With
   an older witness left, a group at 2^64 - 2 can still have the promotion that no node can execute recorded; the engine then refuses
   it, so the group stops serving but no term wraps. Upgrade the witnesses first.

### 6.2 What it touches

| | |
|---|---|
| Witness | One bound in the promotion proposal (6.1, 8). No state-file or message change |
| Wire format | No. `Hello.term` exists; the frames, sizes and `SNCREPL6` stay |
| Replication protocol | **Yes, one receiver rule:** a standby takes on a newer term instead of ignoring it (and refuses the one invalid term). An old primary sees nothing new. No cutover is needed (INF: each side's messages are unchanged) |
| Disk format | No. The superblock's `term` field exists; one more write per term change on a standby |
| Flags, client API | No client or flag change. `Engine::promote` gains the authorized term as an argument |
| Accepted contracts | None changed. It implements R4 for a standby. `SYNC_READINESS.md` 3 item 2 is corrected to say the standby adopts the term. P6a stays as written |
| Rust | None (no replication) |

### 6.3 Trying to break A1

| Case | What happens |
|---|---|
| Crash after the commit, before the answer | The node restarts at the new term with its old data. It is unproven, so not promotable; it links and catches up as usual |
| A diverged or wrong-space primary | Refused by the earlier checks; no term is adopted. A same-history tail conflict is found by the primary after the answer: the term is adopted, the copy stays unproven |
| **The directory's term no longer says how far the copy got** | A standby that adopted `T` and never caught up has a directory at `T`. Restore step 4 of `REPLICATION.md` uses "exactly the term of the standby's directory" as a prerequisite. It already calls that necessary, not sufficient, and a standby at `T` that fell behind passes it today. The text must say so plainly (part of ST-2) |
| `--rejoin`, restart yield, `--resume-single-copy` | They need the record to *name this node* as primary at its own term. A standby is not named, so a higher stored term opens none of them (FACT-SRC, `snc_server.cpp`, the `rec->primary != rec->slot` check). The slice checks every other reader of a standby directory's term too (Duet) |
| An old backup of the primary is put back | Its term is now older than the standby's, so it is fenced instead of followed. Intended by R4 |
| Two primaries at the same term already exist | A1 prevents the state, it does not repair it |
| A restarting primary's probe | It is a real Hello, sent before the restart decision (`engine.cpp`, `restart_check`), so it can raise the standby's term even if the primary then yields or holds. Under witnesses the record has already confirmed that term for this primary, or no record exists yet. A probe that times out while the commit waits ends in exit 11, and the supervisor's retry is answered |
| **Trust assumption:** a primary whose term is wrong and high, below 2^64 - 1 | The standby believes the term of a primary that passes every identity check, as it already believes its records. A corrupted or hand-edited term therefore spreads. The superblock's checksum catches damage, not an edit. The result is a standby whose term is not the record's, so the witnesses do not promote it (availability, not safety); without witnesses nothing bounds it |

### 6.4 Tests for the slice

Each must fail before the fix, by the assertion named.

1. `plain`, `quick`, `usual`, `cleared` end to end: `proven=1` at the primary's term, then promotion with every balance.
2. `no_witness`: the old primary is fenced; only one node acknowledges.
3. `test_lease_wire` `test_proof_frames`: a Hello at a newer term is answered only after the term is durable, and its
   proof is then taken. This replaces today's assertion that the proof is ignored, which is the behaviour being changed.
4. A refused Hello (each refusal status) leaves the superblock unchanged.
5. A crash held between the commit and the answer: restart, then case 1's outcome.
6. A checkpoint held open on the standby while the Hello arrives: no deadlock, and the link comes up after it.
7. A link of the older term is dropped when another shard's Hello raises the term.
8. Promotion against adoption, both orders, with a pause after the guard has authorized `t`: adoption first, the
   promotion is refused with nothing changed; promotion first, the adoption is discarded and the pending Hello is judged
   at the new term. Once by a witness, once by `FORCE`.
9. The highest term: a Hello and a seed at 2^64 - 1 are refused with nothing written; a promotion from 2^64 - 2 is
   refused; a start on a superblock at 2^64 - 1 is refused. At the witness: a pair proven at 2^64 - 2, its primary
   killed, and the linear `SLOT` record keeps its primary and term.
10. A restart probe at a newer term, then the primary yields, holds or serves: the standby is at that term, unproven.

Mutants to catch: no commit before the answer; adoption before the history check; proof kept across the term change;
`promote` computing its own term; the highest term accepted by the engine; the same by the witness proposal.

## 7. On a build without the fix

**Prevent it.** Return a failed node with `--rejoin`, which reads the witnesses' record, moves the old directory aside
instead of deleting it, and seeds.

**Notice it.** After a failover, compare the two nodes' STATUS. A standby with a lower `term` than its primary cannot be
promoted. `proven=0` alone is not this defect: every standby reports it until its first proof.

**Neither sign is a reason to clear a directory.** The primary can look healthy and still lack acknowledged data that
only the standby holds (AFR-R-59, PR 732). In every case: if a majority of witnesses does not answer, or a step cannot be
established, stop, keep both directories and change nothing. Directories are **moved** aside, never deleted, and kept
until the standby reports the primary's term and `proven=1` and the data has been checked. First see which case it is.

**Case A: the primary serves.** It is a live seed source.

1. The witnesses' linear record (`SLOT`) names this node as primary, for this space, at the term its STATUS reports.
2. Its copy covers every acknowledged write on every shard.
3. Stop the standby, move its directory aside, and start it on an empty one with `--standby --seed-from`.

FACT-RUN for the mechanics (`workaround`, 3 of 3, there with a cleared directory).

**Case B: the primary is on a conflict hold** (`ha-hold`, exit 10 or 8). It does not serve and cannot send a seed, so
`--seed-from` would only wait. After runbook step 0 (both nodes stopped, both directories copied):

1. The linear record names the held node as primary, for the space in its directory, at exactly its directory's term. If
   it names the other node, a promotion was decided: go to runbook step 5.
2. The operator has independent evidence that the held node's copy, the one to be kept, covers every acknowledged write
   on every shard. The hold itself says only that the copies could not be matched.
3. Leave the standby stopped, remove `ha-hold`, start the primary with `--resume-single-copy <term>`, and wait until it
   serves.
4. Move the standby's directory aside and start it on an empty one with `--seed-from`.

FACT-RUN at term 1 (`experiments/afr_standby_term/hold.py`, `output_hold.txt`), 3 runs each. This order ends in a correct
failover on main `b550718`, on the two-copy follow-up `edd16597` and on the fixed build `9bf81faa`. Starting an empty
standby with `--space-uuid` first, as the runbook said, is never promoted on the first two and is promoted on the third.
After a changed shard count that order is refused, with or without the fix (PR 721; `tests/test_two_copy.py` t7d).

If the primary is already dead, start it again on its own directory (FACT-RUN: it served every acknowledged balance).

ST-3: the "Conflict hold" step of `REPLICATION.md` gives the order of case B. Its "Limits" need no entry for `usual`: the
fix (PR 748) removed that limit.

## 8. Decisions for the owner

cody accepted ST-1 to ST-3 on 2026-12-27 (`docs/handoff/AFR_R60_Owner_Decision.md`). ST-4, the build go, followed
the same day (`docs/handoff/AFR_R60_Build_Go.md`; plan `docs/AFR_STANDBY_TERM_BUILD_PLAN.md`). The recommendations below are those of revision 3.

| | Question | Recommendation |
|---|---|---|
| **ST-1** | Record AFR-R-60 as a DEFECT rather than a known limit? | Yes. Accepted rule R4 already requires the missing step |
| **ST-2** | Fix it by adopting the primary's newer term at the handshake, durable before the answer (A1), with the promotion order and highest-term rules of 6.1 and the restore-runbook wording of 6.3? | Yes, once Codex and Duet approve revision 3 |
| **ST-3** | Change the runbook now with section 7, as its own small docs PR, after running case B above term 0? | Yes, it does not wait for the build |
| **ST-4** | Build go for one C++ slice with the tests of 6.4? | Not yet. Ask after ST-1 and ST-2, and after PR 721 (S3) merges |

## 9. Not run

TLS; `--control` clusters; more than one machine; an async pair; a pair with `--standby-reads`; `quick` without
witnesses; any build of A1. `term_only` shows that the right stored term is enough, not that A1's code is right.
