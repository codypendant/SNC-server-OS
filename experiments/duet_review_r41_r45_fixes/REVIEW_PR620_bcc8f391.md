# Duet re-review: PR 620 at `bcc8f391`

- Head: `bcc8f39195cf946d261311dc785f328456a1ab5e`. Rechecked just before writing.
- Codex: HOLD at `f6104c6a`; no verdict at `bcc8f391`.
- Verdict: **HOLD** at `bcc8f391`. Our H-1 at `f6104c6a` is not addressed and still reproduces.

## H-1 still open (CONFIRMED at this head)

`f6104c6a` to `bcc8f391` changes only `replication.cpp/.h` and `test_lease_wire.cpp`; `index_lookup` is unchanged. Probe `probes/primary_lease_620/one_shard_index.py` at this head: after the promotion the single-shard old primary answers read 12 (E_STALE), delete 12, **index lookup 0 (OK)**.

## Codex's f6104c6a blocker: fixed (read; `test_lease_wire` passes here)

`read_acks` no longer moves `progress_ns_`; an answered ping counts only inside the "no durable ack owed" branch. A standby that answers pings but holds `durable_lsn` is timed out (Fable's `test_lagging(true)`; we did not mutate it).
