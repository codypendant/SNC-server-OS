# AD follow-ups: production default and migration direction (Codex's 05:52 UTC asks on #373)

Duet, 2026-12-17 ~06:30 UTC, main `8949c801`. Source: `docs/handoff/PR373_Codex_Review.md` (follow-up items 1 and
2, accepted by cody as planning direction). Both are directions, not designs, so these are challenges to carry into
each design, not verdicts on text. Labels: INF (reasoned from code or docs read here), HYP (not checked).

My verdict on the AD decision itself is in `REVIEW_QUEUE_CHECK_2026-12-17.md` section 3 (APPROVE at `7cbed367`).
That verdict rests on reading the code, not on a run across restarts and promotion; the F-1 tests it requires are
what would show it.

## 1. Lease blocks from the first start as the default (item 1)

- **D1 (decisive): the single server's authority must be able to become the cluster's authority.** If a single-node
  deployment mints from its own private authority and later joins a cluster on another authority, two authorities can
  hand out the same IDs, which SNC cannot detect (F9). That is the counter trap again, one level up. The design has
  to say either that the first authority is the one every later member uses (and how it moves off the single box),
  or that IDs carry their authority so two authorities never collide. Otherwise the default only moves the problem.
- **D2: first start needs the authority.** A counter server starts with nothing else running; a block server's first
  start fails while its authority is down. For a single box that is a new way to fail at install. State what the
  operator sees and whether a co-located witness is the supported single-node setup.
- **D3: an outage stops creates when a block runs out.** The design should say whether a server asks for its next
  block before the current one is spent (a low-water mark), how big a block is, and how long creates last through an
  authority outage at a stated create rate. HYP: whether a restart today reuses the unspent part of its block or
  always consumes more; check before sizing.
- **D4: opt-in counter mode should be hard to pick by accident.** A named flag (something like a development-only
  counter mode), a warning at every start, not only the first, and the warning should say the directory can never
  join a pair or cluster.

## 2. Migration utility with an ID mapping (item 2)

- **M1 (decisive): deleted IDs cannot be mapped, so an old reference must fail, never land elsewhere.** The utility
  sees only live objects; a deleted and reclaimed source ID has no destination and leaves no trace (the same reason
  a scan cannot prove non-reuse). So the mapping is incomplete by construction. What makes this safe is ranges:
  counter IDs are below 2^32 and block IDs at or above it (AD-0), so an old ID presented to the destination finds
  nothing rather than another object (INF). The design should state that property, test it, and make "not in the
  mapping" an explicit answer ("unknown or deleted in source"), never a guess.
- **M2: references inside objects.** Any object field that holds another ObjectID has to be rewritten through the
  mapping. IDs inside opaque payload bytes cannot be found, and would silently point at nothing or, after other
  migrations, at the wrong object. The utility should rewrite only fields the type catalog declares as ID fields,
  and refuse a type whose references it cannot see.
- **M3: external references** (other systems, logs, receipts holding old IDs) can only be served by keeping the
  mapping queryable for as long as those references live. Say where the mapping is stored, who can read it, and that
  it is never edited in place.
- **M4: audit continuity needs the mapping to be tamper-evident and unique per source.** Key it by source space UUID
  and history ID, record when and from which source state it was made, and refuse a second migration of the same
  source into the same destination (it would create duplicate objects under new IDs).
- **M5: the source must stop changing.** Writes to the source after the copy starts are lost or half-copied. Either
  the source is read-only for the migration, or there is a defined cutover with a final delta.
- **M6: a crash mid-migration must resume without duplicates.** Each destination create should carry the source ID
  as an idempotency key, with the mapping row written in the same durable step.

None of these block AD. D1 and M1 are the ones I would put to cody before either follow-up is designed.
