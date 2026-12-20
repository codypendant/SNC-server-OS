# Lease authority restored from an older copy: does it reissue ObjectIDs? (AFR-R-34, AFR-R-19)

Status: **evidence and proposed options, docs and an experiment only.** No engine, witness, wire or format change.
The fix options in section 6 are for cody to decide; nothing here is authorized to build. AFR-G-01 stays PARTIAL.
Base: `main` at `16e1fb2`. Labels: FACT-SRC (read in code), FACT-RUN (run here), EXT (outside source, cited), INF
(inference).

Owner rule this is checked against (cody): an issued ObjectID never identifies a different object under any supported
recovery or failover history.

## 1. Result

**The gap is reproducible.** A lease authority whose witness state is restored from an older copy keeps its identity
and hands out lease blocks it already issued. Whether a node accepts the repeated block depends on whether it holds
evidence above the block's start (section 3); whether it then mints an acknowledged ObjectID again also needs it to
serve the slots those IDs hash to (N5). Counts below are per run; three runs, identical
(`experiments/afr_witness_restore/output.txt`).

| Case | History | Outcome | Count |
|---|---|---|---|
| A1 | all three witnesses restored to a copy taken before 4 blocks | **reissued**, identity unchanged | 4 of 4 blocks |
| A2 | one witness restored, all three up | not reissued (the current members answer) | 0 of 4 |
| A3 | the witness that saw the takes restored, the one that missed them back, the newest down (F9 window) | **reissued**, identity unchanged | 4 of 4 |
| A4 | two witnesses restored, all three up | not reissued | 0 of 4 |
| A5 | two witnesses restored, the newest down | **reissued**, identity unchanged | 4 of 4 |
| A6 | all three state files deleted, `--new-state 1` (control) | blocks from 2^32 again, **identity changed** | 4 of 4 |
| N1 | the primary's own directory restarts after A1 | **refused** ("below one this directory used") | 0 of 8 acked IDs |
| N2 | async pair: standby verified, then missed every create; A1; standby promoted | **reissued**: promoted with the old primary's block | **8 of 8** acked IDs |
| N3 | sync pair (no degrade): standby holds every create; A1; standby promoted | **refused** ("a replicated ID is in the fresh lease block") | 0 of 8 |
| N4a | a second space on the same authority starts after A1 (first primary stopped) | **reissued** | **8 of 8** |
| N4b | as N4a, first primary still running on its block (not restarted) | **reissued**, both keep minting the same IDs | 8 of 8, then 8 of 8 more |
| N5 | second group of one static cluster (in memory, `--shards 1`) starts after A1 | **block reissued and accepted** (same lease as group 0), but no identical ID minted: the groups' slots are disjoint | 0 of 64 IDs |

A6 is the wiped case: the node checks already refuse it (`test_lease_witness`), because the identity changes. A2 and
A4 are the restores Paxos heals by itself: a proposal reads a majority and takes the newest chosen value
(`tools/paxos.h:221-243`), and phase 1 meets the current acceptor.

## 2. What the code was expected to do, read before running [FACT-SRC]

- The `leases` machine is one Paxos value per authority, `next N id X by TAG` (`tools/snc_witness.cpp:254-297`). A
  take reads the newest chosen value from a majority and proposes `next N+count`. Its only memory of issued blocks is
  `N` in the witnesses' state files. The authority ID `X` is chosen once and copied with the state, so a restored copy
  keeps it (AFR_LEASE_REUSE 7.7 says so: "the ID does not detect it").
- Paxos is safe only while acceptors never forget a promise or an acceptance (`docs/PAXOS_BALLOTS.md` section 1, F9).
  A majority answering from older state chooses an older `next` again. Prediction: A1, A3, A5 reissue; A2, A4 do not.
- A node checks each block against its own evidence only (`src/core/engine.cpp:2242-2260`): another authority ID, or
  a block below `max(lease_hi, next_lease)` of its own superblock, is refused. A promotion also refuses a block holding
  any ID it received by replication (`engine.cpp:1669`, `max_lease_seen` raised on every installed record, deletes
  included, `shard.cpp:1942`). Prediction: N1, N3 refused; N2 (no record received, no seed after the block), N4 (a
  directory that never saw the block) reissue. A standby's other evidence: a seed copies the source's `next_lease`
  (`src/core/seed.cpp:146`, `:316`), and its checkpoint raises `next_lease` above every installed ID
  (`engine.cpp:1804`); the L1-E handshake carries the authority ID but no lease position, so a verified standby that
  received nothing holds no evidence.
- An ObjectID is lease and sequence only (`include/snc/object_id.h`); a shard mints sequentially and skips IDs outside
  the slots it owns (`shard.cpp:377-381`). Prediction: two groups of one cluster with disjoint slots mint disjoint IDs
  from one lease (N5), until a slot moves.

Every prediction held. A running durable node never asks for a block mid-run: the only callers are a start
(`engine.cpp:1248`), a promotion (`:1634`) and an in-memory start (`:762`).

## 3. Root cause

The authority's counter has exactly one durable home, the witnesses' acceptor state, and nothing outside it records
the high-water mark of what was issued except the directories that used the blocks. A restore of a majority of that
state (or a minority, in the F9 window) is indistinguishable, inside the authority, from an authority that simply has
not issued those blocks. Nodes compare a new block only with their own history: a start refuses a block whose `lo` is below the directory's
exclusive high-water `max(lease_hi, next_lease)` (`engine.cpp:2256`; `lo` equal to it is accepted, correctly), and a
promotion also refuses one whose `lo` is at or below a lease it received (`max_lease_seen >= lo`, `:1669`). In the
simple A1 history the first take after the restore starts at the restored copy's `next`, the lowest block issued after
the copy, so any evidence of any later block refuses it (N1, N3); later takes start higher, and only evidence above
their own `lo` refuses them. The take is accepted when the requester holds no such evidence: a standby that received no
record of any later block (N2), any other space on the same lineage (N4), a new directory, or an in-memory node (no
superblock, `engine.cpp:760-763`). Accepting a repeated block is not the same as minting an acknowledged ID again:
that needs the same lease and the same sequences in slots the requester serves (N4: all slots; N5: disjoint slots,
so no common ID).

The identity check (L1-D) does not help: it names the lineage, not its position in it.

## 4. Classification against the rules

- **This confirms an open item, it does not find a new one**: AFR-R-34 already lists "rollback or copy of the
  witness state with the same ID and no evidence on the node" as not covered (`docs/SNC_GUARANTEES.md`). New here:
  the counts, which requesters are exposed, and that nothing logs it.
- **Restore is not a supported history today.** Witness-state restore is excluded for Profile B
  (`PAXOS_BALLOTS.md` 6 E1, 9.3) and proposed OUT OF CONTRACT with mandatory production detection (AFR-R-19). Under
  that exclusion cody's rule is not violated by these runs; but there is **no production detection**: N2 and N4 reissue
  silently, with nothing logged at the authority or the node.
- **N2** combines the restore with a failover to a standby lacking the acknowledged creates: async (run here) or an
  ungated sync degrade (the other AFR-R-34 loss history, not run). Without the restore it is safe: every promotion
  takes a fresh block (AFR_LEASE_REUSE H5, "with blocks: no"). The restore alone turns it into a reissue. A
  witness-gated sync pair (m = 2) was not shown to be exposed (N3); an operator promotion after a gated degrade was not
  traced.
- **N4** puts one ID in two spaces of one lineage. G-01 says "within a space"; the lineage premise (one lineage may
  serve several spaces) relies on the authority's blocks being disjoint across them, which the restore breaks. Whether
  that breaks cody's rule depends on whether IDs are ever compared or moved across spaces of one lineage (under
  `--control`, objects keep their IDs when they move between groups); left for the classification decision.
- **N5** is not a reissued ID today, but the block is reissued. INF, not run: after a slot move into the second group,
  with the same shard count (lease `lo + shard`), that group mints in the moved slot from the same lease and sequence
  stream, so it would mint IDs the first group acknowledged there with sequences above its own minter's: deleted ones
  silently, live ones abort the node ("ObjectID minted twice", `shard.cpp:750-752`), a crash, not detection. N4b
  (`docs/AFR_SPACE_LINEAGE.md`) is design only and changes nothing today.

## 5. Prior art (primary sources, own words)

- **Active Directory, RID master.** A domain controller compares the VM-Generation ID the hypervisor exposes with the
  value stored in its database; when they differ (a snapshot was applied or the VM copied), it discards its local RID
  pool and takes a new invocation ID, so it cannot hand out RIDs again from the restored pool [EXT: Microsoft Learn,
  "Virtualized domain controller architecture"]. Without that ID, the restored DC is quarantined when it tries to replicate with update numbers that are not above what
  a partner last saw (USN rollback protection, same page). For a whole forest recovery, the procedure has the operator
  raise `rIDAvailablePool` on the RID Manager object by 100,000 after restoring the RID master, so that no DC allocates
  a RID issued after the backup [EXT: Microsoft Learn, "AD Forest Recovery - Raise the value of available RID pools"].
  The 100,000 is a fixed step the page does not derive: a margin, not a bound.
- **TiKV PD, `pd-recover`.** Rebuilding a lost PD cluster with its second method takes an explicit `-alloc-id` that
  must be larger than the largest ID already allocated, found from the old leader's logs or monitoring, a record
  outside the lost state; the docs suggest a generous value but give no rule [EXT: PingCAP docs, "PD Recover User
  Guide"]. The jump is an operator step with a margin, not automatic detection.
- **Kafka KIP-853.** A KRaft voter is identified by its replica ID plus a directory ID that `kafka-storage format`
  generates once and stores in `meta.properties`; a different directory ID means the disk was replaced, so the
  replacement is treated as a new voter [EXT: KIP-853, Apache wiki]. Correction to Duet's lead 6: an opt-in
  `controller.quorum.auto.join.enable` (default false) lets such a controller remove its stale voter entry and add
  itself. INF (the KIP does not discuss backups): it covers the wiped case (our A6, already caught by the authority
  ID), not a restore from backup, which keeps the directory ID.

Common pattern: none of them detects a restore from inside the restored state. They use an outside signal (the
hypervisor's generation ID, a partner's high-water mark) or an operator recovery step that jumps the allocator past
anything issued, by a margin chosen by judgement.

## 6. Fix options (for cody; none authorized)

- **F-0 Keep the exclusion.** Restore stays out of contract (E1, G1, G2). Cost: none. Leaves N2 and N4 silent in
  production; R-19's "mandatory detection" stays unmet.
- **F-1 Recovering acceptor** (`PAXOS_BALLOTS.md` section 7, designed, not built). Needs an explicit `--recover 1`
  and a versioned witness state line, so it closes A3 only when the restore is declared; never A1 or A5. It is needed
  for R-19's HA and placement machines anyway, whatever is chosen here.
- **F-2 Requester high-water, fail-closed authority.** `LEASES TAKE` carries the requester's authority ID and highest
  used lease; the authority stops issuing when a report is above its `next` (not at it: `lease_hi` is exclusive, so a
  healthy latest holder reports exactly `next`). Wire change, a durable "halted" state in the leases value (format),
  a version rule (old witnesses ignore the extra token, `snc_witness.cpp:266`). Catches only a requester with evidence
  asking first; in N2 and N4 the evidence holder is stopped.
- **F-3 Declared recovery with a jump** (AD forest recovery, `pd-recover`). A restored authority refuses takes until
  an operator raises `next`. "Highest lease of every reachable node" misses stopped directories (N2, N4a) and a lone
  `--leases` authority cannot list the spaces it serves, so safety rests on the margin or on reading every superblock
  offline. Format change, tooling.
- **F-4 Clock floor on `next`** (QA review C), a **mitigation, not a closure** (Codex HOLD at `6a72dc0b`, item 1).
  Each take issues from `max(next, 2^32 + (now_s - E) * 2^24)`, `E` a fixed epoch. A restored copy then issues above
  blocks taken long enough before the restore, with no declaration and no evidence on the requester, which would cover
  N2 and N4 in the histories run here. It does not close reissue: with whole-second clock reads, two takes in one
  second around a restore return the same block (Codex: takes at E+10.010 s and E+10.990 s, restored `next` = 2^32,
  count 2^16, both get [4462739456, 4462804992)); a continuous floor overlaps on a fast enough restore; one take may ask
  for up to 2^32 leases (`snc_witness.cpp:268`), 256 s of floor advance; issuance that runs ahead of the floor is lost
  with the rollback, so logging it recovers nothing; a witness clock behind an earlier take's reopens it; and a clock
  ahead burns lease space for good (`next` never goes down, 2^24 leases per second of forward error, the 2^56 cap at
  `snc_witness.cpp:263` reached at once by a clock about 136 years ahead; Duet review at `6a72dc0b`). Witness
  code only (no wire or format change). Proof obligations before it is relied on for anything: a same-tick restore
  case, a large-count case, clock-step-back and clock-step-forward cases, a bound on how far one take may raise
  `next` above the previous chosen value (refuse and log beyond it), an enforced run-ahead bound (refuse a block whose end passes
  `floor(now) + B`) and a post-start issue delay longer than `B`'s floor time plus skew, and an argument for a proposer
  that was never restarted; until then, overlap is UNRESOLVED.

**No option yet closes the gap.** F-0 is today's position: restore stays out of contract, so cody's rule holds
only because restore is not a supported history, and N2 and N4 are what breaking that rule costs, silently. F-1 needs
a declaration and covers one witness; F-2 needs a requester with evidence to ask first; F-3 needs every directory's
high-water, stopped ones included, or a margin nobody can derive; F-4 overlaps within its floor tick, with large
counts and with clocks that step back, and burns lease space with clocks that step forward. Each option's proof obligations are listed with it; none is recommended for
build until one of them is shown to rule out overlap.

Follow-up design (PROPOSED, not authorized): `docs/AFR_AUTHORITY_REFOUND.md`, a declared restore that brings the
authority back under a new identity above a floor gathered from every directory.

## 7. Not run, unresolved

- Slot moves after the restore (N5's inference); `--control` clusters (placement rolls back with the same state file,
  which adds R-19's placement and HA-term cases; not examined here).
- In-memory primaries with lease blocks: they hold no evidence, so every start after a restore reissues across
  spaces; whether that mode is supported is not stated anywhere read.
- Whether objects imported by a slot move raise `max_lease_seen` (decides N5 after a durable restart).
- Witness-gated sync degrade followed by an operator promotion of the left standby.
- A2 and A4 heal only if the current witness answers within 300 ms (`paxos.h` broadcast); not stress-tested.
- Deleted acknowledged IDs on the in-sync standby (N3 with deletes): INF from `shard.cpp:1942` (deletes raise
  `max_lease_seen`) and the standby checkpoint raise (AFR_LEASE_REUSE 7.6), not run.
- Multi-host timing; only loopback processes.

## 8. Review

Three reviewers (Opus subagents) were told to break the reproducer, the code reading and the options.
- Reproducer: no count was an artifact (N2's block is the old primary's, 16-byte IDs compared). With the restore
  made a no-op the script reports DIFFERS for A1, A3, A5, N1-N5. Fixed: N3 and N5 passed vacuously without the
  restore, N1 printed a fixed 0, A cases did not check that 4 blocks were taken or the identity; now all enforced.
- Code reading: no detection path catches N2 or N4; no new same-space history under a witness-gated configuration.
  Applied: N5 is in memory; N2 also covers ungated degrade; the exact evidence rule (section 3); N5's inference
  qualified; this confirms R-34's open item; N4 left for decision; line references.
- Options and prior art: four sources reread; wording corrected (AD quarantine and margin, PD method, KIP-853
  inference). F-2's off-by-one and unnamed wire/format/version costs, F-3's stopped-directory gap, F-1 needing a
  declaration; proposed F-4.
- Codex HOLD at `6a72dc0b`: F-4 overlaps within one floor tick and with large counts, so it is a mitigation, not a
  closure, and section 6 now says no option closes the gap; N4b's verdict did not check its second batch (fixed, with a mutation
  that changes only that batch and reports DIFFERS); sections 1-3 scoped to the exclusive bound, the first restored
  take, and repeated blocks versus repeated IDs.
- Duet APPROVE as evidence at `6a72dc0b` (reran 1 of 1 as recorded; restore no-op control DIFFERS on nine cases):
  F-4's forward-clock gap added to section 6 with its two obligations.

## 9. Reproduction

`python3 experiments/afr_witness_restore/restore_reissue.py BUILD [RUNS]`: real `snc_witness` (three, replicated) and
`snc_server` processes, fresh state per case, every work directory removed afterwards. It exits 1 if any count differs
from section 1, so it fails loudly once a fix lands and the record must be updated. It is an experiment, not a ctest
entry: a recorded gap, never a red test on `main`. Uses `main`'s start rules (`--space-uuid` on both pair members);
the cluster-admission N1 slice changes them and the script will need the primary-first start then.
