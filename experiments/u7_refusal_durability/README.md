# U-7 crash reproduction: replies whose justifying state a crash loses

Evidence for [docs/U7_REFUSAL_DURABILITY.md](../../docs/U7_REFUSAL_DURABILITY.md). Recorded before either engine
changed; this directory and `rust/examples/u7_refusal.rs` only drive them. The Rust engine now implements the rule
(the row "after the U-7 fix" below); [output.txt](output.txt) keeps the runs from before it. C++ is unchanged.

- `repro.py ENGINE BINARY [SCENARIO]` (root, Linux): the server's data directory on ext4 on a loop device. An
  account is created (balance 100, acknowledged durable), then the filesystem is frozen (`fsfreeze` flushes, then
  blocks every write) and the backing image is copied: the disk a power loss at that instant leaves. Probes run, each
  on its own connection; the server is killed, the copy is served, and the probed object is read back.
  - `refusal`: W withdraw 100 (held), P1 withdraw 50, P2 deposit with `expected_version` 1, P3 default read
    (control), P4 `allow_undurable` read.
  - `existence` (finding U7-A): H a create (held); its ObjectID is predictable (next sequence of the lease). E1
    deposit with 3-byte args, E2 op 9999, E3 the create op as an exec, all on H's ID; E4 op 9999 on a never-minted ID
    (control).
  - `overload` (C++ only, finding U7-C): server with `--waiter-budget-bytes 1`; W held, then O1 deposit 1 (refused
    by R1 admission after its lookup and `validate`), O2 the same deposit to a never-minted ID, O3 withdraw 1, which
    fails `validate` on W's undurable balance.
- `rust/examples/u7_refusal.rs`: `refusal` and `existence` on the Rust `Shard` API in process; the crash is dropping
  the shard with the held records still in the user-space WAL buffer.

Run: `python3 repro.py cxx BUILD/snc_server existence`, `python3 repro.py rust rust/target/release/snc_rs_server`,
`cd rust && cargo run --release --example u7_refusal`. Output, three runs of every combination: [output.txt](output.txt).

## Result (ran 2026-12-11, cloud container, engines at 0948576)

| Target | refusal | existence | overload |
| --- | --- | --- | --- |
| C++ `snc_server --shards 1` | **violation 3/3**: `INSUFFICIENT_FUNDS` and `VERSION_CONFLICT` v2 at once; recovered balance 100, v1 | **violation 3/3**: `E_BAD_ARGS` (carrying v1) and `E_UNKNOWN_OP` for H at once; recovered H is `E_NOT_FOUND`; control `E_NOT_FOUND` | **violation 3/3**: O1 `E_OVERLOADED` carrying v2 (recovered v1); O2 `E_NOT_FOUND`; O3 `E_APP`: the status alone tells present from absent and `validate` passed from failed |
| Rust `snc_rs_server` | none 3/3 (all withheld) | none 3/3 (all withheld) | n/a (no admission) |
| Rust `Shard` API | **violation** | **violation** (`BadArgs` v1, `UnknownOp` released) | n/a |

- C++ with the U-7 fix (branch `claude/u7-cxx-*`, not merged until B1 closes): refusal, existence and overload each
  20/20 "no probe answered from state the crash lost"; overload's O1, O2 and O3 are all `E_OVERLOADED` version 0.
  Output: [output-cxx-fix.txt](output-cxx-fix.txt).
- After the Rust U-7 fix (later than this table): `cargo run --release --example u7_refusal` reports no violation,
  P1, P2, E1 and E2 stay pending until the crash; `rust/tests/u7.rs` pins it.
- The default read (P3) is withheld in every engine: the freeze really held the write back.
- The Rust server shows nothing because its shard thread commits the whole batch before answering, and the commit
  blocks on the frozen filesystem, so the probes are never executed before the crash (D-8, lock step).

Limits: one shard, one host, no replication; the crash is at the moment of the freeze (every completed write
durable). The window is real without a freeze: in C++ a reply is sent while the earlier write waits for its group
commit (50 us timer plus the device's write latency); the freeze only makes it deterministic.
