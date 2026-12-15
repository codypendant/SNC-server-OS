# AFR-R-36: bounded design for durable index lookups (for review)

Status: **PROPOSED design, for review.** cody approved the contract direction ("Wait like reads (U-7 rule)") on
2026-12-14 and asked for the minimal design and its performance cost before any implementation is merged
([handoff/AFR_R36_Owner_Decision.md](handoff/AFR_R36_Owner_Decision.md)). Evidence of the defect:
[AFR_R36_INDEX_DURABILITY.md](AFR_R36_INDEX_DURABILITY.md). A prototype exists on branch
`claude/afr-r36-index-prototype` (3aa1261). It is evidence for this design, not a candidate for merge. CORE_CONTRACTS
R-5 and AFR-G-29 keep their current classification until an implementation is tested and verified.

## 1. Contract (cody, 2026-12-14)

An index lookup must not return a result based on an in-memory index change that could still be lost under the
applicable durability guarantee: inserts, deletes, key changes and missing-key results included. Unchanged: results
are hints, callers re-read returned ObjectIDs, cross-shard lookups are not atomic snapshots. Not claimed: linearizable
index semantics. Not built: MVCC.

"Applicable durability guarantee" = `Shard::durable(lsn)` (`shard.h:561`): the local WAL, plus the standby's ack while
a sync standby holds acknowledgements. The same boundary default reads wait for under U-7.

## 2. Design

**D1. A pending-change table per shard.** Every in-memory index change is made after its WAL record is logged and
carries that record's LSN: insert, erase, both halves of a key change, delete, standby install, slot-move staging and
drop. Each change whose LSN is not yet durable is entered in `pending[(index_id, key)] = max LSN` (a hash map), with
an LSN-ordered queue to expire entries; `release_waiters` pops the queue as LSNs become durable and erases a map entry
once its LSN is no longer the newest for that key. Inserts are tracked like removals, so the rule does not depend on
which entries happen to be visible.

**D2. A per-slot state LSN.** A slot seal, stage, activation or unseal is an index change for every key in the slot:
`index_find` skips entries in slots the shard does not serve. Each slot keeps the LSN of its last state change while
that LSN is undurable; a lookup that shows or skips an entry in that slot waits for it.

**D3. `index_find` computes a wait LSN** = max(`pending[key]`, `last_lsn` of every entry it shows, slot-state LSN of
every entry it shows or skips). It shows current state; it no longer filters on durability. The `last_lsn` term covers
unchanged-key updates (a deposit makes alice's newest state undurable without touching the index).

**D4. Prove, don't re-evaluate.** The IDs are copied at observation time T and answered once the wait LSN is durable.
Why that is safe: every in-memory change that shaped the answer for this key at T has an LSN at or below the wait LSN,
and the WAL is recovered and replicated as a prefix (within the existing fault model; AFR-F-01 is separate), so once that LSN is durable every surviving state (crash
recovery or failover) contains all of them. The answer is then the key's state at T, and that state can no longer be
lost. Re-evaluating at release instead would see changes made after T, which may be undurable again: either a retry
loop that a hot key can starve, or a second wait. The prototype's tests show answering T's state is enough.

**D5. Asynchronous waits on the U-7 machinery.** No shard thread blocks. The gathering shard holds its own part as a
waiter of a new kind `GATHER` (gather slot and generation in `resp.req_id`); a serving shard holds its `INDEX_RESP` as
an existing `REMOTE` waiter. `release_waiters` (WAL flush, standby ack) completes them. `Waiter` stays 256 bytes.

**D6. Admission (P-U7-1).** A part that would wait reserves its waiter, including the bytes of the IDs it holds;
with no room it is refused `E_OVERLOADED` with no IDs. A part that need not wait is never refused for waiter room.

**D7. Partial failure and fencing (P-U7-2).** Any part that is not OK makes the whole answer that status **with no
IDs**, in process as on the wire (today `finish_gather` passes the other parts' IDs along with an error). Held parts
are answered `E_FENCED` with no IDs on `withdraw()`, and a shard that has withdrawn refuses a new INDEX query
`E_FENCED` at once instead of holding it. A standby still answers `E_STANDBY`.

**Bounds.** Pending entries are at most one per undurable index change; they expire with the WAL and the standby's
acks, the same window that bounds undurable writes and their waiters. Held lookups are bounded by the waiter budget.
A gauge reports the table's size.

**Out of scope.** An `allow_undurable` form of lookup; cross-shard snapshots; keeping old index versions.

## 3. Alternatives and prior art

- EXT, PostgreSQL: "Visibility information is not stored in index entries, only in heap entries" and each match is
  checked against the query's snapshot ([docs](https://www.postgresql.org/docs/current/indexes-index-only-scans.html)).
  Dead entries stay in the index until vacuum, so a deleted row's entry is still found and judged by the heap. That
  is option A (answer from the latest durable state). For SNC it needs the old entries and an old-version check, an
  MVCC piece cody ruled out; SNC erases at apply instead.
- EXT, CockroachDB: a read that meets a pending write intent waits ("enters the `TxnWaitQueue` to wait for `TxnA` to
  complete") ([transaction layer](https://docs.cockroachlabs.com/docs/v25.2/architecture/transaction-layer)). D3 to
  D5 are the same idea per key: the pending entry plays the intent and the waiter the wait queue, keyed by LSN.
- EXT, Graefe et al., "Controlled lock violation" (SIGMOD 2013,
  [doi](https://dl.acm.org/doi/10.1145/2463676.2465325)): a reader of data whose commit is not yet durable may proceed
  but must not complete before that commit is durable. D4 and D5 are this rule for lookups; U-7 already applies it to
  reads.
- EXT, FoundationDB: reads are served at a committed (durable) read version (cited in
  [U7_REFUSAL_DURABILITY.md](U7_REFUSAL_DURABILITY.md) section 4).

## 4. Prototype evidence (branch `claude/afr-r36-index-prototype`, not for merge)

It implements D1 as a linear list of removals (no inserts, no hash map), D3 without D2, D4, D5 and D6 without the ID
bytes. Results:

- `test_u7` U11 (two shards, owner's WAL held; delete, A-to-B key change, deposit, create, each looked up from the
  owner and the other shard; a quiet key; fencing; waiter budget 1) passes, and 9 of 9 deliberate breaks fail it.
- The real-process repro on the prototype: 9 of 9 withheld, no violation (`experiments/index_removal_durability/prototype-output.txt`).
- Three adversarial reviewers (scripts and patches in `experiments/index_removal_durability/prototype_qa/`):
  - QA3, real processes, could not break it: power-loss images with 1, 2 and 4 shards (A-B-A, delete and recreate, 40
    accounts on one key, `max_results` below the match count), random load with freezes (0 mismatches; main: 48), a
    sync pair with the standby stopped, killed and promoted over (held lookups `E_FENCED`, no contradiction).
  - QA1 found a real hole, closed by D2: an undurable seal hides a slot's entries and the lookup answers OK with none;
    a crash brings the object back (`test_qa36a.cpp`, FACT-RUN). Also the in-process partial-failure IDs, closed by D7.
  - QA2 found that a lookup reaching an already withdrawn shard is held and later answered OK (FACT-RUN), closed by
    D7; that the linear removal list costs 200x per lookup at 100,000 pending removals under ASan, closed by D1's hash
    map; and that a GATHER waiter does not count its IDs, closed by D6.

## 5. Performance implications

- **Lookups that need not wait:** one hash probe in the pending table when it is not empty, plus a max over the
  entries shown and their slots' state. Expected to be within noise; to be measured.
- **Lookups that wait:** a lookup touching a key changed in the current commit window waits for that group commit
  (one group commit; the S6 R640 runs show a WAL flush EWMA of 4-7 ms under checkpoint) or, with a sync standby, for
  its ack. This is the same cost a default read pays on a just-written object. A shared key that changes constantly
  (many accounts on one email) makes most of its lookups wait. No starvation: the wait LSN is fixed at observation.
- **Memory:** 256 bytes per held part plus its IDs (budgeted); about 24 bytes plus the key per pending change (not
  budgeted, bounded by the undurable window, gauged).
- **Measured on the prototype (linear list, so worse than D1):** a quiet-key lookup with 40,000 pending removals took
  0.26 ms median (QA3, release). 100,000 pending removals made 1,000 unrelated lookups 1.9 s instead of 9 ms (QA2,
  ASan).
- **Before merge:** a preregistered dev-VM comparison, implementation vs main, `net_bench` with the CP-1A mix (5%
  index): throughput, index p50/p99, share of lookups that waited. Not run.

## 6. Regressions (each must fail on main and on the matching mutation)

| Case | Test | Fails on main |
|---|---|---|
| Unchanged-key deposit | U11 deposit; repro `deposit` | yes (repro 3/3) |
| New indexed object | U11 create; `test_index_wire` durable (lookup held until the standby acks) | yes |
| Delete | U11 delete; repro `delete` | yes |
| A-to-B key change, negative lookup on A | U11 rekey (A answers none only after durable; B shows it) | yes |
| Missing key never written | U11 quiet key answers at once; a never-written key to add | must pass on both |
| Crash recovery | repro.py power-loss image, all scenarios; hosted durability workflow (needs root and loop devices) | yes |
| Failover | sync pair: standby stopped, promoted over; held lookups `E_FENCED`, new primary shows the pre-write set (from QA3 `sync.py`) | yes (main answers at once) |
| Cross-shard fan-out | U11 from the owner (GATHER) and the other shard (serving); 4-shard power-loss case | yes |
| Slot seal and unseal | QA1 `test_qa36a` (seal, unseal) | yes |
| Withdrawn shard serving | QA2 case | n/a on main (answers durable only) |
| Pending table at scale | 100,000 pending changes, quiet-key lookup cost | n/a |

## 7. Decision for cody

Approve D1 to D7 as the implementation design (recommended), or change it. On approval: one C++ slice built from the
prototype, with the regressions above, mutation checks, three-way review, the performance comparison and CI, unmerged
until Codex reviews it.

## 8. Implementation (2026-12-15, branch `claude/afr-r36-index-fix`, for review)

cody approved D1 to D7 as one slice on 2026-12-15 (`docs/handoff/AFR_R36_Owner_Decision.md`). Built as designed,
with these differences:

- **D1, removals only.** Inserts make no pending entry. Every entry a lookup shows waits on its object's `last_lsn`
  (D3), which is at least the LSN of the record that inserted it (no assignment lowers `last_lsn`). An inserted entry
  that is not shown (slot not served, past `max_results`) changes nothing the answer claims. The mutation that drops
  insert entries was caught by no test, which is why they were removed.
- **D1, no entries for replication installs.** A standby answers no lookups, and `Engine::promote` waits until every
  shard has made all it installed durable (`standby_settled`) before it serves.
- **D1, delete key.** `run_delete` now takes the key before the delete op's apply. Before, a delete op that cleared or
  rewrote the key erased nothing under the old key: the lookup answered "none" at once, and on main the ID stayed in
  the old key's list for good (QA-A).
- **D6, IDs kept by the gathering shard.** Every ID the gathering shard keeps while any part of the lookup is still
  outstanding (its own part's, and those returned by other shards) is charged as waiter bytes until the lookup
  answers; with no room the lookup is refused `E_OVERLOADED` with no IDs. Only the part that completes the lookup is
  not charged (its IDs leave at once). So a lookup whose own part need not wait can still be refused when the budget
  is full and it must keep IDs while another shard's part is outstanding. Found by QA-B (own part waiting) and Codex's
  review of bd694cc7 (own part done or released while another shard's part waits). The gather itself is charged too
  while a part is outstanding (Duet, at fd13802: lookups waiting on another shard's part held gathers on the asking
  shard outside its budget, bounded only by the other shards' waiter budgets; U18 shows 254 such lookups counted as 0
  bytes at fd13802).
- **D7, standby status.** A shard that has itself withdrawn still answers a new lookup started on it `E_STANDBY`, as
  before (only an INDEX query reaching it from another shard is `E_FENCED`). Clients see an error either way.
- **Gauges.** `index_pending` (pending table size). Shards also count index parts answered and held (`ShardStats`,
  printed at server exit).

**Scope note (Codex, approval of ccb80b07).** A single-shard engine charges a held lookup only its 256-byte waiter
plus its IDs (U15); no gather is charged there, so the number of gather slots it holds is bounded only indirectly
(by the waiter budget through those waiters).

**Tests** (each fails on main and on its matching mutation): `test_u7` U11 to U17 (U17: three shards, the IDs kept
while a third shard's part waits; a, own part done; b, own part released first; c, fencing; U18: the gathers of
lookups waiting on another shard); `test_index_crash` (fork and crash,
10 scenarios: deposit, create, delete, A to B, A to B to A, delete and recreate, slot seal, unseal, delete op that
clears the key, delete op that rewrites it; 9 of the first 10 fail on main, `create` was already safe there);
`test_index_wire` `failover` (replication paused, rekey, promote: the held lookup on the old primary is `E_FENCED`;
main answers it at once, 3 of 3).

**Mutations:** 23 tried, 19 caught. The 4 missed were the insert and install entries above, removed as redundant.

**Performance** (preregistered in `experiments/index_removal_durability/perf/PREREG.md`, run on the dev VM, result in
`perf/devvm-20261215/`): PASS on all four rules. Closed-loop throughput 257,519 vs 263,554 ops/s (0.98x); open-loop
total p99 3.01 vs 2.82 ms; index p99 1.08 vs 0.62 ms, below main's deposit p99 (3.80 ms) as expected; main answered
227 lookups "none" for accounts that existed, the fix 0; 186 of 4.16 M index parts waited. Unique emails only: the
shared-key worst case is not measured.

**Adversarial QA** (three reviewers, scripts outside the repo): real processes (crash images with 1, 2 and 4 shards,
random load, sync-pair failover) could not break it: 0 violations in 171,598 checked answers, main violated in every
run. The two holes found in code (QA-A, QA-B above) are fixed with regressions. Not fixed here: the pending table is
gauged but not budgeted (about 40 bytes per undurable removal, the same window that bounds undurable writes).
