# Duet review: PR 807 at `a9641c74` (it moved during the review from `6f13c857`)

"Rust witness: failed saves and system errors say what C++ says; more replies compared"

- **Head:** `6f13c857` at start. During the review it moved to **`a9641c74`** ("Merge main into the Rust witness corrections", on top of "Merge PR 810's head into the Rust witness corrections"). `a9641c74` was checked again at the end and was unchanged. The witness files (`rust/src/witness/`, `snc_rs_witness.rs`, `sys.rs`, `tests/witness.rs`, `README.md`) are byte-identical between the two heads (`git diff 6f13c857 a9641c74` on them is empty).
- **Codex:** no "Codex independent review at `<sha>`" comment on PR 807 at start or at end.
- **Verdict: HOLD at `a9641c74`, for scope only.** The new head carries all of PR 808 (`44173a59`, `9cef3c96`) and PR 810's `e027a936`: 14 files against main (fail_calls.cpp, test_server_cli.py, numbers.rs, snc_rs_server.rs, …). The body still says "Rust files only" and lists 5 files. Merging 807 now would merge 808, which I HOLD (see REVIEW_PR808), and 810, which I haven't reviewed. The witness change itself I would approve as it stands at `6f13c857`. Either take 808 and 810 back out, or merge them first and say so in the body.

## Ran
At `6f13c857`:
- fmt, clippy `-D warnings` (with and without faults): clean. `cargo test --release`: 150 passed. faults tests: 17 passed. cross_engine 6/6, ring 1/1, differential seeds 1–3: 10/10 each. `test_server_cli.py` on C++ and on Rust: pass.
- `witness.rs --ignored` against the C++ snc_witness, seeds 1, 2, 3: 11/11 each (33/33).

At `a9641c74`: the same suite. 151 passed; faults 17; cross_engine 6; ring 1; differential 3×10; test_server_cli on C++ (c1–c11) and on Rust: pass; witness.rs seed 1: 11/11.

Probes (the binaries were built at `6f13c857`; the witness source is identical at `a9641c74`):
- `probes/p807_saves.py`: 14 faults, each on both witnesses. In each, 6 clients send PREPARE/ACCEPT with rising ballots until the witness dies. Then I compare every PROMISE/ACCEPTED it acknowledged with the state file it left. The faults:
  - each of the 6 DEBUG FAIL-PERSIST steps (after 20 good saves);
  - the state directory's tmpfs remounted read-only mid-run;
  - a full disk (a 64 KiB tmpfs filled mid-run);
  - the state file replaced by an empty directory, and by a non-empty one;
  - the `.tmp` path turned into a directory;
  - fsync of the file, and of the directory, failing with EIO through an LD_PRELOAD shim (`probes/shim.c`);
  - `close` of the `.tmp` failing.
- `/proc/self/mem` and `/proc/self/clear_refs` as the state file (`read error`), and `/sys/bus/pci/rescan` as the state file (`cannot open`, even as root): `probes/p807_readerr.out`.
- `link`/`linkat` failing with EEXIST, EPERM and ENOSPC at `--new-state` (the `create … appeared` and `link to` texts): `probes/p807_link.out`.
- 5 mutants (`probes/mut807.sh`).

## Results (run)
- **Safety: no acknowledged reply is missing from disk, on either witness.** In every fault on both witnesses, acknowledged PROMISE/ACCEPTED replies that aren't in the state file: 0. Each death was exit 3, and the failing request got no reply. To check that the probe can see the bug: mutant M2 (a failed save swallowed) gave 44,254 acknowledged ballots that weren't on disk.
- In all 13 faults that both witnesses report, both give the same exit status (3) and the same text, and leave the same files. That includes the paths the PR lists as not tested: `read error`, `cannot open`, `link to` and `create … (it appeared …)`.
- Mutants:
  - M1 wrong step name: caught by a_failed_save_stops_alike.
  - M2 failed save swallowed: caught.
  - M3 `(os error N)` back: caught by both tests.
  - M4 continue after a directory fsync fails: caught.
  - M5 `link to`/`create` swapped: **survives the suite**, as the PR expects. My link shim catches it.

## Findings
- **S1 (HOLD): the head carries PR 808 and PR 810** (above).
- **N1: one save difference is left and not listed.** If `close()` of the `.tmp` fails, C++ stops (`cannot save state: close DIR/st.tmp: Input/output error`, exit 3, before any reply). Rust ignores the error when the file is dropped and keeps answering (run). This is safe, because the fsync before it succeeded. But the README now lists only the host message as a difference. Either list this one or check `close`, for example with `File::sync_all` followed by an explicit `libc::close`.
- **N2: the untested paths can be tested.** The `/proc` and `/sys` files, and an LD_PRELOAD shim on `link`/`linkat` in the way 808's `fail_calls.cpp` works, reach all four texts without a race and without a second user. M5 shows the gap is real.
- **N3 (inferred, not seen to fail):** Rust ends with `std::process::exit(3)`, which runs atexit handlers while other threads keep running. C++ uses `_exit(3)`. The state lock is held across the exit, so no reply that depends on the state can leave, and none did in my runs. `_exit` (`libc::_exit`) would match C++ exactly.

## Read
- The diff (paxos.rs `save`/`step`/`sync_dir`/`create_state`/`Node::open`, snc_rs_witness.rs, witness.rs) and C++ `tools/paxos.h` `save`/`fatal`/`load`.
- The reply paths in `handle`: every PROMISE and ACCEPTED is returned after `store.save()`, and the store lock is held through it.

## Not run
- `rust-witness.yml`'s Python suites (ballots, hardening, lease, readiness/failover, test_cluster/test_migrate with mixed witnesses).
- Network namespaces (`ip` is missing here).
- Seeds 2 and 3 of witness.rs at `a9641c74` (they passed at `6f13c857` with identical witness source).
