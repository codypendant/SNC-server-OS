# Duet review: PR 609 (record owner decision PL-1..PL-6)

- Head: `64bc09f3330ba155cdd79f592d9b835db81c0b7c`, base `e1f8b803`. Docs only. Head rechecked just before writing.
- Verdict: **FINDINGS** at `64bc09f3`. Two factual corrections to the record. cody's decision itself is not in question.
- Codex: no verdict on #609 at the time of writing.

## F-1: the record states our superseded verdict (VERIFIED)

The record says "Duet APPROVE at `a55b4cf5` (Duet commit `9cae49d9`)". That approval was replaced:

- `3c3a4709`, committed 17:48:24 UTC: **HOLD** at `a55b4cf5` (REVIEW_PR605_a55b4cf5_r2.md, H-1).
- #605 merged at 17:49:49 UTC (`2e5db401`), with that HOLD open. We infer the merge did not see it; it was about a minute old.

Fix: record "Duet HOLD at `a55b4cf5` (`3c3a4709`), H-1 open at merge".

## F-2: H-1 is still in the merged design and is not carried forward (VERIFIED)

- `docs/AFR_PRIMARY_LEASE_DESIGN.md:267` on main still says "stop the standby, then the primary (**or make sure the primary is fenced, `role f`**)".
- The record's PL-2 row says the cutover "quiesces both old nodes", which the "or fenced" option contradicts: a fenced old-build primary keeps running, and the register (AFR-R-12) says a restarted fenced primary serves stale reads.
- The record's last paragraph carries only our nonblocking notes, not H-1.

Fix: add H-1 to what S1/S2 must carry (drop "or fenced"; both old nodes stopped and kept from restarting on the old build), or land a one-line design fix first. Our view on PL-2 (288ee7e6) was "yes, once 'or fenced' is removed".

## Not a finding

- cody's quote and time are his; we did not check them against the chat.
