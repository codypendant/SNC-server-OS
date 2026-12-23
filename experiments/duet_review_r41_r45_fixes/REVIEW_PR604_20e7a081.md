# Duet review: PR 604 (runtime superblock write refuses a missing or wrong-size file)

- Head: `20e7a081cc19209a723618cdd90a34b62af3dff4`, base `31d144bd`. Head rechecked just before writing.
- Verdict: **APPROVE** at `20e7a081`.
- Codex: APPROVE at the same head (2026-12-23 16:59 UTC).
- This closes the #583 open item "`write_superblock` re-creates a wrong-size file at runtime" (our #583 note), in both engines.

## Runs (CONFIRMED, this machine)

- `test_afr_r33` passes, T37 included. `test_lease_authority` passes (it calls `write_superblock` directly in 9 places).
- `cargo test --release`: all pass.
- `ctest -LE slow -j4`: 83 of 89. The 6 failures:
  - `test_port_auth`, `_admin`, `_client`: this machine has OpenSSL at another path (`/opt/openssl-3.5.10/bin/openssl` not found). Environment.
  - `test_ports`: "two picks share a port block", also alone. Python-only; this PR changes no Python (INFERRED unrelated).
  - `test_witness_hardening`: passes alone.
  - `test_pilot`: the known red.

## Callers (read)

Every C++ caller that writes into a fresh directory calls `init_superblock_files` first: engine fresh path (`engine.cpp:1298`), seed (`seed.cpp:321`), `xengine write`. The runtime caller is `Engine::commit_superblock_` (`engine.cpp:533`). Rust: `init` now calls `create_files`; the only other write is in `Shard::open`, after `recover` already refused a wrong size.

## Mutants (CONFIRMED)

| Mutant | Result |
|---|---|
| C++ fix reverted (re-create and write on) | T37 fails: "write with a damaged superblock.b exited 0" |
| Rust fix reverted (`create_files` and write on) | `a_write_refuses_a_file_missing_or_of_the_wrong_size` fails |
| C++ checks only `superblock.b` | **survives**: `test_afr_r33` passes |
| Rust checks only `superblock.b` (`skip(1)`) | **survives**: `cargo test` passes |

## Notes (nonblocking)

- N-1: runtime damage to `superblock.a` is untested in both engines (the last two mutants). The stacked test-only PR plans to cut `.a` for our #600 note; it should cover the runtime write too.
- N-2: T37 calls `write_superblock` in a child process, not through a running server. That a node really stops at its next superblock write rests on `storage_fatal` aborting (read, not run).

## Limits

- One machine; ext4 in a container. We did not run clippy or fmt.
