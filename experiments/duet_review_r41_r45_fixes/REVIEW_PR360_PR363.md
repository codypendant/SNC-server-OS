# Duet review of #360 (AFR-R-39) and #363 (RustNet research note), 2026-12-16 ~23:45 UTC

Heads checked with `git ls-remote`: #360 1af89151, #363 dc44ddaf. Neither had a queue row or a Codex verdict in the repo
or on the PR when checked.

## #360 refuse oversized metadata files unread (AFR-R-39): APPROVE at 1af89151
- CONFIRMED: test_afr_r33 passes 3 of 3 here (Release, 4 vCPU), T17 included.
- CONFIRMED, mutation: T17 fails (child abort, exit 134) with (a) the size check in `read_file` disabled, (b) the cap
  removed from `read_lease_authority` only, (c) the cap removed from `read_superblock` only. The history cap alone was
  not mutated separately (covered by (a)).
- By reading: the history cap `32 + 8 * 65536 + 4` matches the largest valid file the parser accepts (n <= 65536).
  The uncapped files the PR lists (WAL segments, checkpoint manifest and parts, node/placement, witness state) stay
  open, as the register says.

## #363 [Codex] RustNet prior art (docs only, authorizes nothing): APPROVE at dc44ddaf
Spot-checked against the pinned upstream (fetched from raw.githubusercontent.com at a850fed7):
- CONFIRMED: tag v1.8.0 peels to a850fed7293c0f5f8dba402afb42b3fe35c42c9d (git ls-remote); LICENSE is Apache 2.0.
- CONFIRMED in USAGE.md: `--no-resolve-dns` (reverse DNS on by default), `--sandbox-strict`, `--headless-details
  basic|full`, `--capture-accounting`, `--show-localhost`, `--duration`, `--output jsonl|jsonl-delta|json`; JSONL v1
  replaces a stale queued snapshot under backpressure and exposes `runtime.snapshot_generation`; jsonl-delta is schema 2.
- CONFIRMED in SECURITY.md: Landlock filesystem 5.13+, network 6.7+, TCP only, UDP not restricted.
- Not checked: the note's other upstream claims (eBPF attribution, platform alternatives, profiler scope). Nothing was
  built or run, as the note itself says.
