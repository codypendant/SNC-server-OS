# Duet review: PR #794 at ce6e25c6

- Head: ce6e25c6794a3f700b495b62a9e0e7ef70448060 (checked with gh api at start and end; unchanged). Base #791 at 6321aed1.
- Slice: `git diff origin/pr791 origin/pr794`, 6 files, +44 -22, as the brief said (two commits: 63eccf3d, ce6e25c6).
- Codex: no issue comment, review or verdict on #794 at the end of this review.
- Verdict: **HOLD at ce6e25c6** (small asks; the term check itself is right and well tested).

## Ran (counts)
- C++ Release build (OpenSSL 3.5.10): snc_server, snc_witness, snc_ctl, xengine, test_afr_r33, ring_script.
- cargo fmt --check, clippy -D warnings (default and faults): clean.
- `SNC_REQUIRE_DIRECT=1 cargo test --release`: 149 passed, 0 failed, 24 ignored.
- faults: placement 1, init_crash 1, server 15: all pass.
- Ignored: cross_engine 6/6, ring 1/1, differential seeds 1,2,3: 10/10 each.
- tests/run_on_engine.py test_server_cli.py: C++ pass, Rust (head) pass; Rust at #791 fails (admin port words), so the new test bites.
- Probes (out/probes): term_probe (14 cases x dirs by each engine x both engines), order_probe, start_probe (1/2/4 shards, durable first start, restart, in memory, admin/client port taken, no --port, --cpus x257), clientport_probe, base_vs_head (Rust #791 vs #794 vs C++).
- Mutants (8): killed M1 drop check, M2 off-by-one (>= MAX-1), M3 wrong message, M4 port 7000, M7 admin "(os error 98)" (all by test_server_cli); M6 (placement never on restart) killed only by faults placement test. **Survived: M5, M8.**

## Run results
- Term 2^64-1 on a Rust-written dir: both refuse exit 1 with the same words, no file changed (superblocks included). 0, 1, 2^63, 2^64-3, 2^64-2: both start; term kept on disk. Newest slot only MAX / older slots MAX: both refuse with the same "generation N with different contents". Newest slot MAX with bad CRC: both start. MAX + lease_hi=0, MAX + role standby, MAX + wal segment damaged, MAX + superblock.b missing, MAX + io_fence missing: same as C++.
- C++-written dirs: Rust refuses all ("ckpt written by another engine"), pre-existing, so cross-engine term cases ran only one way.
- New dir: placement line printed 2x by Rust #791, 1x by #794 and C++ (1 and 4 shards). No --port: both 7400. --cpus x257: same words, exit 2, no dir.

## Findings
1. (test gap, in slice) The "placement judged twice" fix has no test: M5 (`if true` in place of `if block.is_none()`) passes every Rust test and test_server_cli on Rust. Ask: assert one placement line on a new directory (both engines). Also M8 (die() printing "(errno 98)") survives: the bind words are not asserted on Rust.
2. (ordering, from where the new check sits) Term 2^64-1 plus an unknown entry in wal/ (e.g. wal/x): C++ exit 1 "the superblock's term is not a valid one"; Rust aborts with "snc storage: unknown entry in WAL directory: x". Cause: Rust's fence_wait lists wal/ before the check; C++ checks the term before list_streams. Both leave files unchanged. Ask: document or reorder.
3. (pre-existing, makes a PR claim incomplete) Client port taken: C++ aborts before making anything (no directory); Rust (#791 and #794) creates the whole space (superblocks, io_fence, role, wal), takes a lease block, prints the placement line, then exits 1. The PR's "kept different" row names only abort vs exit 1. Ask: say so in the row or bind first.
4. (pre-existing, note) Rust HEALTH/STATUS say term=0 always; C++ says the superblock's term (e.g. 18446744073709551614). "Both start at 2^64-2" is true, but they report different terms.
5. (note, inferred) behaviors.tsv rust column still "no" for the five rows the PR says it completes; probably updated by the behavior-list thread (guess).

## Read
Slice diff; engine.cpp open path (1060-1200); wal_format.h Superblock/kMaxTerm; conn_set.cpp die/bind; snc_server.cpp admin listen, --cpus; Rust shard.rs start/create/recovered, space.rs foreign_state, node.rs files, wal.rs streams; test_server_cli c1/c4/c7/c9; rust.yml.

## Not run
Superblock placement on XFS/btrfs loop mounts (needs root mounts); dm-log-writes durability job; loom; --control/--witness starts (not in Rust Stage 1 slice); an unplaced superblock with term MAX (C++ judges placement before the term, Rust after; not crafted, so this order is inferred from code only); hosted CI.
