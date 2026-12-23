# Duet review: PR 620 (primary lease, slice S1, AFR-R-09)

- Head: `c5e8ce6c5e59b2f50b49439dd62c813e251eafef`. Rechecked just before writing.
- Codex: HOLD at the same head (22:40 UTC): the grant uses a clock sample taken before the ping is read.
- Verdict: **HOLD** at `c5e8ce6c`. We agree with Codex's blocker (by reading) and add two untested gates.

## Runs (CONFIRMED, this machine)

- `test_lease_wire`, `test_replication`, `test_primary_lease.py` (b1, b3, b5, b5d): all pass.
- `stale_reads.py 3 none`: 0 of 3 runs stale; 45,560 to 49,060 reads per run answered E_STALE; none with another balance.

## Mutants (CONFIRMED)

| Mutant | Caught by |
|---|---|
| `alone_ok` checked without its term (`!= 0`) | test_replication |
| `clear_alone` before READY removed | test_primary_lease b1 (28,320 stale reads) |
| promotion wait removed | test_replication |
| start wait removed | test_replication |
| follow-ups not held without authority | test_replication |
| **create and delete gate removed** (`run()` for non-EXEC kinds) | **nothing** |
| **index gate removed** (`index_lookup`) | **nothing** |

## Codex's blocker (agreed by reading)

`Shard::poll_replication` takes `now = repl::lease_now()` once, then `Receiver::poll` reads the socket and, for `kFramePing`, sets `grant_until = now_ns + kLeaseNs` with that earlier sample. A ping that arrives after the sample gets a grant that starts before it was received, which is the wrong side of 5.2. Same pattern for the standby read lease in `Sender::read_acks`. Codex measured a 150 ms overlap in a wire-level probe; we did not rerun it.

## F-1: create, delete and index refusals are untested (CONFIRMED gap, INFERRED consequence)

With either gate removed every test passes. A cut-off old primary would then answer from old state, for example a delete of an object created on the new primary since the cut answers "not found" at once, with no write needed (INFERRED from `run_delete`; not run). Add to b1: after the promotion, a delete, a create and an index lookup sent to the old primary answer E_STALE.

## Read, no issue found

- `authorized()` returns true without a sender; in the reference pair both nodes have `--replica-of`, so a promoted node gets a sender and is gated (test_health Pair, read).
- DEGRADE and NOT READY both go through `not_ready()`, which now calls `set_alone(eng.term())`.

## Codex's availability note

Agreed by reading: progress now needs `ping_acked_ >= ping_sent_`, so with an RTT above L/4 an answering standby can look silent. Not run.
