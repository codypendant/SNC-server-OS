# AFR-R-36: index lookups answer from undurable writes

Status: **PROPOSED**, evidence and options only. No engine change. Source: outside review "Claude Duet", relayed by
cody 2026-12-14 (finding 1, "undurable deletes in index lookups", medium).

## 1. Finding

Duet's claim: deleting an account, or changing its indexed email, makes an index lookup report it gone before the
change is durable; a crash brings it back.

**FACT-RUN, and wider than claimed.** Any undurable write to an indexed object hides it from the lookup, not only
removals. `experiments/index_removal_durability/repro.py` (real `snc_server`, ext4 on a loop device, `fsfreeze` to
hold the write and take the power-loss image, the method of `experiments/u7_refusal_durability/`):

| Scenario (W, held by the freeze) | L1 `INDEX alice@x` during W | After the crash | Runs |
| --- | --- | --- | --- |
| `delete` alice | no entry | finds alice | 3 of 3 violation |
| `rekey`: `set_email` bob@x | no entry (bob@x also none) | finds alice | 3 of 3 violation |
| `deposit` 1, key unchanged | no entry | finds alice | 3 of 3 violation |

Controls in every run: W is not acknowledged, a default `get_balance` on alice is withheld (U-7 holds for reads), and
the undurable addition bob@x is hidden. Output: `experiments/index_removal_durability/output.txt`.

The `deposit` row needs no crash to mislead: alice is durable throughout, yet the lookup says she has no entry until
the deposit's group commit lands.

## 2. Root cause (FACT, code at 03d3f35)

- Removals take effect at apply time: `Shard::remove` erases the index entry before the DELETE is logged
  (`shard.cpp:856`); a key change erases the old key and inserts the new one at apply (`:714-715`); a standby's
  `install_indexed` does the same as it installs (`:2253-2254`).
- `index_find` (`:1308-1321`) shows an entry only if the object's newest state is durable
  (`durable(o->last_lsn)`). That hides undurable additions, but it also hides a durable object whose newest write is
  undurable, and it cannot see an entry that was already erased.

So the lookup answers from the newest (undurable) state in every case except an undurable addition. The code comment
("a racing update may hide an entry") and CORE_CONTRACTS R-5 record the hiding; the U-7 inventory
(`docs/U7_REFUSAL_DURABILITY.md`, the "index lookup results" row) excluded index lookups on the premise that they
"hide non-durable states already". The premise holds for additions only.

## 3. Why this is a contract question, not only a fix

CORE_CONTRACTS R-5: "Index results are hints: the caller MUST re-read the objects it acts on. Whether a durable older
match should be returned instead of hidden is **UNDECIDED**." AFR-G-29 relies on the re-read, but an empty answer gives
the caller no ID to re-read, so the hint rule does not cover a false "no entry".

Every fix decides R-5 one way or the other:

- **A. Answer from the latest durable state.** Keep, per undurable write to an indexed object, the key the object had
  before it and the LSN range in which that key was its state; show an ID under key K when the state holding K is
  durable and the write that ended it is not. Answers R-5 "yes, return the durable older match". No waiting. Cost: one
  small record per undurable write to an indexed object (every deposit on an account), drained at each group commit;
  a lookup scans the pending records.
- **B. Answer from the current state, sent once what it observed is durable (the U-7 rule).** Remember each undurable
  removal (key, ID, LSN) until it is durable; a lookup shows every current entry under K and holds its answer until the
  newest LSN it observed (current entries and pending removals under K) is durable. Answers R-5 by removing the hidden
  case: an answer never reflects an undurable state. Cost: a lookup on a key with in-flight writes waits up to one group
  commit, like a default read; plumbing for the wait (a REMOTE waiter for the per-shard answer, a held own-partition
  part of the gather, `E_FENCED` on withdraw) and waiter admission taken before the lookup (as M-U7 does for
  mutations), so an overload refusal reveals nothing.
- C. Leave it, and document that a lookup may omit an object with an in-flight write (R-5 "hide", AFR-G-29 extended to
  empty answers). Fixes nothing Duet found.

**Recommendation: B.** It is the rule cody already accepted for every other post-lookup reply (U-7), so lookups stop
being the one exception; it also ends the no-crash false "no entry" of the `deposit` row; it adds bookkeeping only for
removals, not for every write. The wait is the same one a default read already pays. No format, wire or WAL change.

## 4. Not covered

- Standby reads and lookups served after promotion use the same code; B covers them because the waits use `durable()`.
- `allow_undurable` has no index form today; B does not add one.
- A multi-shard gather can still combine per-shard answers taken at different moments (no cross-shard snapshot); that is
  R-5's "hints" and is unchanged.

## 5. Decision for cody

Pick how R-5 is answered for index lookups: B (recommended), A, or C. On B or A, the C++ fix is its own slice with a
regression test built on the repro (all three scenarios), a mutation check, three-way review and CI, like #268.
