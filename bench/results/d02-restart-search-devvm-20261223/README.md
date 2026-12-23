# Restart time on full retained segments: whole-segment frame search (exploratory)

**EXPLORATORY.** Cloud dev container (4 vCPU Xeon @ 2.10 GHz, kernel 6.18.44, virtio disk), not the R640.
Warm page cache. Six interleaved pairs. Not a preregistered measurement; nothing is decided from it and nothing
was optimized.

**Question** (Codex/Duet notes on #577): recovery now searches every scanned WAL segment end to end for frames
past the end of the log (`refuse_lost_flushes`, `src/core/storage.cpp`), at an 8-byte stride. What does that
cost on a restart that replays full retained segments?

**Setup.**
- Data: `snc_bench --shards 2 --objects 100000 --seconds 20 --no-checkpoint --no-restart --no-pin`
  (main at 31d144b plus #604): 4,389,690 records, 1,617.5 MiB written, 26 full 64 MiB segments (13 per
  shard), no checkpoint, so recovery replays every segment.
- Arms, same commit, same flags (`-O3`): `main` as built; `nosearch` = the one-line patch `nosearch.patch`,
  which skips the search and nothing else.
- Each run: `cp -a` of the pristine directory, `sync`, then `restart.cpp` (open the engine, print
  `Engine::recovery()`, stop). Arms alternate within each pair. Built from the repository root after
  `snc_core` (as in the README): `g++ -std=c++20 -O3 -Iinclude -Itests bench/results/d02-restart-search-devvm-20261223/restart.cpp
  build/libsnc_core.a build/libsnc_tls.a /opt/openssl-3.5.10/lib/libssl.a /opt/openssl-3.5.10/lib/libcrypto.a
  -lmimalloc -lxxhash -luring -lpthread -ldl -o /tmp/restart`.

**Result** (`results.txt`, seconds):

| arm | total, median (min-max) | WAL replay, median |
|---|---|---|
| main (with search) | 2.764 (2.694-2.846) | 2.652 |
| nosearch | 2.550 (2.345-2.603) | 2.440 |

The search adds about 0.21 s (about 8%) to this restart: about 0.13 s per GiB of retained WAL, or about 16 ms
per 64 MiB segment per shard (shards scan in parallel). It scales with retained WAL bytes, not with records.

**Not measured:** a cold page cache (the container cannot drop caches), the R640, more shards, larger
retention. Recorded only; no optimization proposed.
