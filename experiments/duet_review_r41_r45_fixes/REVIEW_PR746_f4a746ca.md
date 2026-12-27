# Duet review: PR #746 "Rust: the ring between shards, as its own module"

- Head: **`f4a746ca7175ced974841975307ef692227f3502`** at the final recheck (18:3x UTC). Reviewed in depth at `0203e51f`; `f4a746ca` is a merge of main (8b04ebe3). I checked: `git diff 0203e51f f4a746ca -- rust/src/ring rust/tests/ring.rs tests/ring_script.cpp rust/loom` is empty, and the PR's own diff before and after differs only in README context and the `rust/src/sys.rs` header comment. At f4a746ca I re-ran `cargo test --test ring` (16 passed, 1 ignored), the C++ differential (ok) and `cargo build --release` (no warnings). Loom not re-run at f4a746ca (its sources are byte-identical).
- Codex status: **no Codex verdict on #746 at any head** (no issue comment starting "Codex independent review", no PR review). The PR thread has four fresh-Claude reviews by the author's process; the fourth APPROVEs 0203e51f.
- Duet verdict: **APPROVE at f4a746ca** (no blocking finding), with the notes below. Not a substitute for Codex's verdict.

## Ran (all at 0203e51f, worktree /tmp/duet746/w746)

| Command | Result |
|---|---|
| `cargo test --release -j2 --test ring` | 16 passed, 1 ignored (the C++ differential) |
| Built `tests/ring_script.cpp` by hand against the PR's C++ (`src/` and `include/` are identical between #746 and #756's tree; same flags as CMake Release) then `SNC_CXX_RING=.../ring_script cargo test --release --test ring -- --ignored` | `differential_against_cxx` ok (60 scripts x 3000 calls, 6 ring/overflow/batch shapes) |
| `rust/loom`: `cargo test --release --locked -j2` | 4 of 4 loom models passed (49 s) |

Mutants (each restored afterwards; `git status` clean):

| Mutant | Result |
|---|---|
| M1: remove the `fence(SeqCst)` in `Outbox::flush` | **caught**: loom `two_senders_one_sleeper` panicked; `cargo test --test ring` also hung one test (stress) until 300 s |
| M2a: also store `head` after the drain loop (Drop still stores) | survived; equivalent mutant (Drop still runs on unwind), not a test gap |
| M2b: `GiveBack::drop` empty, head stored only after a normal loop end | **caught**: `a_panicking_handler_loses_only_its_message` FAILED |
| M3: `has_room` off by one (one slot less) | **caught**: 5 unit tests FAILED and the C++ differential FAILED |

## Read

`src/ring/spsc.rs`, `src/ring/mod.rs`, `src/ring/sync.rs`, `rust/loom/src/lib.rs` (names only), `tests/ring_script.cpp`, the differential in `tests/ring.rs`, and the C++ `Shard::send_request`, `send_batch`, `flush_batches` (`src/core/shard.cpp:1663-1790`), `sri_claim`, `drain` (`src/native/runtime.cpp`).

- SPSC: Release store of `tail` in `publish` / Acquire load in `drain`; Release store of `head` in `GiveBack::drop` / Acquire load in `has_room` (only when the cached head says full). Index arithmetic is wrapping throughout; `head <= tail <= head + slots` holds. `is_empty` uses Relaxed, which is enough because it only feeds the sleep decision, and that is fenced.
- Wake-up: Dekker pattern (sleeper: store asleep, SeqCst fence, load tails; sender: Release publish, SeqCst fence, load asleep). Correct; M1 shows the tests depend on it.
- Batching matches C++ line for line in what I compared: `kBatchMax` 32 = `BATCH_MAX`; a batch opened on the first request; a single request sent as an ordinary message; a direct request sends the waiting batch first (AFR-G-19); refused batch requests are returned at the end of the turn, after every batch is out (C++ `flush_batches`).

## Attack / findings (none blocking)

1. (low, inferred from reading) The C++ differential covers only `Outbox`/`Inbox` on two shards (send, deliver, publish, flush, drain, sleep, woke, stats). `Requests` (batching, `direct`, `end_turn` refusals) is not compared with C++ by any test in the PR; the module doc says it "Behaves as ... request batches (`Shard::send_request`)". My reading of the C++ agrees, and the second fresh reviewer reported its own model of the batch code matched; a script row for batches in `ring_script` would make that a tested claim.
2. (low) `Inbox::drain` doc says "up to `max` messages (at least 1)"; `max == 0` drains nothing and returns false. C++ `batch_in = 0` does the same, so it is a doc precondition, not a difference.
3. Already reported by the fourth reviewer and not repeated: `publish` does not move overflow (only `flush` does), same as C++.

## Not run

- `ring_script` was compiled by hand, not via the PR's CMake target (same sources and flags; the CMake target itself was not built).
- No run on another CPU architecture (weak memory, e.g. ARM). loom models the orderings, so this is inferred safe, not run.
- The run-loop slice that will use this module does not exist yet.
