# Duet review: PR #755 "Rust witness 2: mint lease blocks and the authority's identity"

- Head reviewed: `eaa2d6fdddf3ade5769c1c14de51f1ed7fa6fe1f` (rechecked with gh api at start and end; base main)
- Codex status: Codex APPROVE at `747ade36` (static, "No local rerun"). No Codex verdict at `eaa2d6fd`. Per the author's comment, eaa2d6fd is 747ade36 with main (#740 merged) merged in; I checked that the Rust diff against main is the lease increment only (serve.rs LEASES, README, workflow step, tests). A fresh-Claude reviewer also approved 747ade36.
- Duet verdict: **APPROVE at eaa2d6fd.** No lease granted twice and one identity in every run, including a scenario the PR's tests do not have (whole group killed at once). Wire and state equivalence with C++ holds for every input a correct node sends; the differences for malformed input are listed in the README.

## Ran

C++: main's tools built Release (`-j2`) from #756's tree (C++ identical to #755's), OpenSSL from /home/user/openssl-3.5.10. Rust: `cargo build --release` at eaa2d6fd.

| Command | Result |
|---|---|
| `SNC_SEED={1,2,3} SNC_CXX_WITNESS=.../snc_witness cargo test --release --test witness -- --ignored` | 5/5 passed x 3 seeds (incl. `mixed_witnesses_grant_no_lease_twice`, `lease_blocks_continue_any_state_alike`) |
| `witness_build.sh` dirs build-one (id 1 Rust), build-two (0,2 Rust), build-rs (all Rust); Python suites in a private network namespace (my own `unshare -n` wrapper; `rust/tests/own_net.sh` needs `ip`, absent here) | `test_paxos_ballots`, `test_witness_hardening` x3 builds; `test_lease_blocks`, `test_lease_witness`, `test_refound_state` x build-two/build-rs: **12/12 rc 0** |
| `build-one/test_cluster`, `build-two/test_cluster` | both ok |
| My probe `probes/allcrash.py`: 6 clients send `LEASES TAKE {1,2,7,65536}` / `LEASES ID` (10%) with random `DEBUG SKIP-COMMIT`, while **all three witnesses are kill -9'd together** every 50-400 ms and restarted in random order; groups C++/Rust/C++, Rust/C++/Rust, Rust x3; 2 seeds | 6 runs, 64-89 whole-group crashes each, 761-1071 blocks each: **0 overlaps, 1 identity, lowest lease >= 2^32** |

Mutants (in /tmp/duet746/w755, restored, tree clean):

| Mutant | Result |
|---|---|
| M1: the change closure reads the witness's local chosen value instead of the proposal's base | survived; **equivalent**: `propose` calls `read_latest`, which learns the newest value into the store just before `change`, so both are the same value |
| M2: the reply keeps the block of the first round (`lo` set only once) while the proposal uses the current base | **caught** by `mixed_witnesses_grant_no_lease_twice` in 3/3 seeds ("a lease was granted twice" / "two identities") |

## Read

`rust/src/witness/serve.rs` (LEASES, `lease_state`), `paxos.rs` `propose`/`read_latest`/`phase1`/`phase2`, against C++ `leases()` in `tools/snc_witness.cpp:254-300` and the client `take_leases` in `tools/control.h`.

Equivalence, by reading: request bounds (1..=2^32), first lease 2^32, limit 2^56-1 checked as `end <= limit`, body `next N id %016x by TAG`, identity `random | 1` kept once chosen, a fresh tag per request so two proposals never count as one, `BLOCK lo hi id` / `ID id` replies, and refusals `bad request` / `bad state` / `lease space exhausted` / `no quorum`.

## Attack / findings

1. (low, known, in README) Malformed input differs from C++: `LEASES TAKE +5` and `TAKE 5x` are `NO bad request` in Rust and grant 5 in C++; a `leases` body like `next N garbage`, `next N id zz` or `next N id` is `bad state` in Rust while C++ reads N and gives a new identity. No correct node or witness sends or writes these (control.h always sends a plain decimal). Inferred from reading; the README states each.
2. (low, C++ defect, known) C++ `lo + count > kLeaseLimit` wraps for a stored `next` near 2^64 and would grant a block from the top of the space; Rust refuses (`checked_add`). Only a corrupted or hand-committed state reaches it. Read, not run against C++.
3. (medium, not in this PR's scope) At this head the Rust witness still has the idle-connection weakness that the author fixed in #756 (`ebe3cb15`, listen backlog 16). If #755 merged and #756 did not, main's Rust witness would be the weaker one. Inferred from #756's diff and comment; I did not run a flood against eaa2d6fd.

## Not run

- The GitHub `rust witness` job itself; the 3-seed random schedules, ballots, hardening and lease steps were run locally as above.
- `test_migrate` at this head (it ran with #756's binary, which contains this code).
- No TLS (the Rust witness refuses `--tls-dir`).
- The lease increment's behavior after restore from an older state file (AFR-R-19) is a known open hazard for both witnesses, not tested.
