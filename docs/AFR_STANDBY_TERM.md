# A standby of an older term is reported READY but can never be promoted (AFR-R-60)

Status: evidence and a **PROPOSED** design. Nothing is built, no contract is changed, no owner decision is recorded.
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
6. **Against a promotion.** `Engine::promote` computes its term from `sb_.term` under `control_mu_`, and the adoption
   takes the same lock, so they run in one order or the other. A promotion decided for term `t` is refused if the node
   has moved past `t - 1`.
7. **A failed superblock write** stops the node, as every other one does.

### 6.2 What it touches

| | |
|---|---|
| Wire format | No. `Hello.term` exists; the frames, sizes and `SNCREPL6` stay |
| Replication protocol | **Yes, one receiver rule:** a standby takes on a newer term instead of ignoring it. An old primary sees nothing new. No cutover is needed (INF: each side's messages are unchanged) |
| Disk format | No. The superblock's `term` field exists; one more write per term change on a standby |
| Flags, client API | No |
| Accepted contracts | None changed. It implements R4 for a standby. `SYNC_READINESS.md` 3 item 2 is corrected to say the standby adopts the term. P6a stays as written |
| Rust | None (no replication) |

### 6.3 Trying to break A1

| Case | What happens |
|---|---|
| Crash after the commit, before the answer | The node restarts at the new term with its old data. It is unproven, so not promotable; it links and catches up as usual |
| A diverged or wrong-space primary | Refused by the earlier checks; no term is adopted. A same-history tail conflict is found by the primary after the answer: the term is adopted, the copy stays unproven |
| **The directory's term no longer says how far the copy got** | A standby that adopted `T` and never caught up has a directory at `T`. Restore step 4 of `REPLICATION.md` uses "exactly the term of the standby's directory" as a prerequisite. It already calls that necessary, not sufficient, and a standby at `T` that fell behind passes it today. The text must say so plainly (part of ST-2) |
| `--rejoin`, restart yield, `--resume-single-copy` | They need the record to *name this node* as primary at its own term. A standby is not named, so a higher stored term opens none of them (FACT-SRC, `snc_server.cpp`, the `rec->primary != rec->slot` check) |
| An old backup of the primary is put back | Its term is now older than the standby's, so it is fenced instead of followed. Intended by R4 |
| Two primaries at the same term already exist | A1 prevents the state, it does not repair it |
| **UNRESOLVED:** a primary whose term is wrong and high | A corrupted or hand-edited term would now spread to the standby. The link is authenticated and the space is checked, but nothing bounds the value. Checking it against the witnesses' record is possible and is not proposed |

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

Mutants to catch: no commit before the answer; adoption before the history check; proof kept across the term change.

## 7. Until a fix is built

FACT-RUN (`workaround`, 3 of 3). After a failover, compare the two nodes' STATUS. If the standby shows a lower `term`
than the primary or stays at `proven=0`, stop it, clear its directory, and start it with `--standby --seed-from`. Do it while
the primary is healthy. `--rejoin` does the same by itself. Once the primary is dead, the way back is to start it again
on its own directory (FACT-RUN).

Proposed changes to `REPLICATION.md` (ST-3), not made here: the conflict-hold runbook always uses `--seed-from` once
the term is above 0, and "Limits" says what `usual` does.

## 8. Decisions for the owner

Codex and Duet give a recommendation on each first. This PR records none.

| | Question | Recommendation |
|---|---|---|
| **ST-1** | Record AFR-R-60 as a DEFECT rather than a known limit? | Yes. Accepted rule R4 already requires the missing step |
| **ST-2** | Fix it by adopting the primary's newer term at the handshake, durable before the answer (A1), with the restore-runbook wording of 6.3? | Yes |
| **ST-3** | Change the runbook now to the workaround of section 7, as its own small docs PR? | Yes, it does not wait for the build |
| **ST-4** | Build go for one C++ slice with the tests of 6.4? | Yes after ST-1 and ST-2, and after PR 721 (S3) merges, since both change the replication path |

## 9. Not run

TLS; `--control` clusters; more than one machine; an async pair; a pair with `--standby-reads`; `quick` without
witnesses; any build of A1. `term_only` shows that the right stored term is enough, not that A1's code is right.
