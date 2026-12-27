# Duet review: PR #770 "Rust Stage 1: several shards in one server"

- Head reviewed: `ec265283c8b57d6ae1ad43798764a415317c7c1c` (rechecked at end). Requested head was `ffe46551`; the head moved
  during the review to a merge of PR 778's base. The slice (`claude/rust-commit-thread...claude/rust-shards`) is byte-identical
  between the two heads (diff of the two slice diffs: 0 lines) and no file under `rust/` changed. Most runs were at `ffe46551`;
  the cross-engine, differential (seeds 1, 2), order and directory probes were rerun against a C++ build of the new head.
- Codex: no "Codex independent review" comment on #770 at either check.
- Verdict: **FINDINGS** at `ec265283`.

## Findings

**F1 (medium, CONFIRMED with a mutant as trigger): a panicking shard thread leaves the server half alive.**
Before this slice the one shard ran on the main thread, so a panic ended the process (as a C++ crash or contract violation
does). Now each shard is a scoped thread and the main thread sits in `wait_stop_signal()`; `rust/Cargo.toml` sets no
`panic = "abort"`. Probe P8 (mutant M4 makes two shards mint the same ID, hitting the `ObjectID minted twice` assert at
`shard.rs:701`): the process stays up, `shard-1` is gone, its port refuses connections, shard 0 keeps serving, and an EXEC
forwarded from shard 0 to shard 1's object never gets an answer (client timeout; no error, no exit). A supervisor sees a
live process. Under the same mutant `in_memory_it_answers_as_the_cxx_engine` hung (>10 min) instead of failing: the test
client has no read timeout. Suggest `panic = "abort"` (or a hook that exits) and a read timeout in the differential client.
The trigger needs a bug; the half-alive outcome is what this slice introduces.

**F2 (low, CONFIRMED): the superblock's `next_lease` differs from C++ at N > 1 shards.** `space.rs hold()` still writes
`lo + 1`; C++ writes `lo + N` (engine.cpp:1347). `snc_ctl high-water` at 3 shards: C++ `next_lease = lo+3`, Rust
`lo+1` (P4, both builds). `high_water` is equal (lease_hi dominates), so no ID reuse found; it is still an on-disk
difference against "no disk format change".

**F3 (low, CONFIRMED): WAL stream names past C++'s limit are accepted.** An empty `wal/s256` or `wal/s1000` beside a good
space: C++ refuses (`unknown entry in WAL directory`, abort; kMaxShards = 256); Rust starts (P6). `s0001` is refused by both.

## Notes (not blocking)
- N1: startup line with `--port 65535 --shards 2`: C++ `ports 65535-65536`, Rust `ports 65535-0` (P10).
- N2: README says a directory with records opens only "with every stream present". If the lost stream held all the
  records (all objects on shard 1, `wal/s001` removed), both Rust and C++ start and answer NOT_FOUND for the acknowledged
  objects (P5). Same as C++; the guard only covers a lost stream when another stream has records.
- N3: the non-ignored suite does not pin the slot map or the forwarded flag against C++: mutants M1 and M2 pass all 138
  normal tests and are caught only by the `#[ignore]` differential (which CI runs).
- N4: pre-existing flake (not in this slice): `a_rust_and_a_cxx_server_never_share_a_directory` failed once of 5 runs
  (seed 3; `snapshot()` unwrap on a file a running C++ server removed), passed 3 reruns.
- C++ -> Rust at N shards cannot happen yet: Rust refuses every C++ directory (C++ init writes a checkpoint) with
  "ckpt written by another engine", directory unchanged, at 2 and 3 shards (P3). Rust -> C++ at 1/2/4 shards is tested by the PR.

## Ran (counts)
- Rust suite at ffe46551: 138 passed, 0 failed, 18 ignored.
- Cross-engine (`--ignored`): 6/6, at old and new C++. Ring vs C++ ring_script: 1/1.
- Differential, seeds 1, 2, 3, 7 at old C++: 16/16 except N4 flake (1 run); seeds 1, 2 at new C++ (via 771's build, same Rust): 10/10.
- Process runner on Rust: 3 pass, 52 not yet, 7 no server.
- Probes (/tmp/duet770/out/probes): P1 132 odd/--no-mint-local/near requests at 3 shards vs C++, forwarded flag and owner
  consistent (only OPEN and SEQUENCED differ: sessions not built, pre-existing); P3-P6 directories; P8 half-alive; P9 3,000
  pipelined requests through another shard, same answers by req_id as C++, versions monotone; P10 ports.
- Mutants: M1 owner by range instead of modulo, M2 near-create not flagged forwarded: survive normal suite, caught by
  differential. M3 all shards one lease: caught by `server.rs a_server_of_four_shards_keeps_everything_across_a_kill` (the differential under M3 hung until the 900 s timeout, another case of F1).
  All restored (worktree clean).

## Read
Slice diff: worker.rs, snc_rs_server.rs, shard.rs, wal.rs, node.rs, id.rs, flags/admin, tests shards.rs/server.rs/differential.rs.
C++: slot_map.h, object_id.cpp, shard.cpp create/send_request/fail_pending/pending_refuse, net/server.cpp forwarded flag,
engine.cpp shard-count and lease rules, storage.cpp list_streams.

## Not run / inferred only
- SIGKILL/SIGTERM under cross-shard load, overload refusal thresholds (C++ pending budget 131072 per shard has no Rust
  counterpart; any threshold difference is inferred, not measured), performance, clippy, loom, dm-log-writes durability.
- Mutation of hash16 (unit vectors exist; not run).
