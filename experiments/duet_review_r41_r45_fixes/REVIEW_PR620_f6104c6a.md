# Duet re-review: PR 620 at `f6104c6a` (primary lease S1)

- Head: `f6104c6adb896694a0fcd020e4d958a2a6d2ac7a`. Rechecked just before writing.
- Codex: HOLD at the same head (23:48 UTC): ping answers now renew the WAL ack deadline, so a standby that answers pings but never acks a frame is not timed out.
- Verdict: **HOLD** at `f6104c6a`. Our F-1 is fixed in the multi-shard case, but the index fix opened a gap on single-shard nodes.

## Read

- Grants and the standby read lease now use `lease_now()` at processing time (both Codex items, read).
- The `index_lookup` gate was **removed**; only `serve_index` (the other shards' parts) is gated.

## H-1: a single-shard cut-off primary answers index lookups (CONFIRMED)

`index_lookup` answers its own partition inline with `index_find`, without `serve_index`. With one shard there is no other part to carry `E_STALE`, so the lookup answers OK.

Probe `probes/primary_lease_620/one_shard_index.py` (the b1 setup with `--shards 1`): after node 1 was promoted, node 0 answered

| Request to node 0 | Status |
|---|---|
| read | 12 (E_STALE) |
| delete | 12 (E_STALE) |
| **index lookup** | **0 (OK)** |

Same gap, INFERRED and not run: on a multi-shard node whose coordinating shard has lost its lease while the other shards still hold theirs (design B8), the stale own part is merged into an OK answer.

Fix: gate the own partition in `index_lookup` too (keep both checks), and add the single-shard case to b1.

## Codex's new blocker

Agreed by reading the diff: `read_acks` sets `progress_ns_ = now_ns` on any newer `ping_ts`, and `poll` uses `progress_ns_` for the WAL ack timeout. Not run by us.
