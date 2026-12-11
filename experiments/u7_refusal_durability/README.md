# U-7 crash reproduction: a refusal whose justifying state a crash loses

Evidence for [docs/U7_REFUSAL_DURABILITY.md](../../docs/U7_REFUSAL_DURABILITY.md). Neither engine is changed; this
directory and `rust/examples/u7_refusal.rs` only drive them.

- `repro.py ENGINE BINARY` (root, Linux): the server's data directory on ext4 on a loop device. An account is
  created (balance 100, acknowledged durable), then the filesystem is frozen (`fsfreeze` flushes, then blocks every
  write) and the backing image is copied: the disk a power loss at that instant leaves. Then, each on its own
  connection: W withdraw 100 (DURABLE), P1 withdraw 50, P2 deposit 1 with `expected_version` 1, P3 a default
  `get_balance`, P4 `get_balance` with `allow_undurable`. The server is killed, the copy is served, the account read.
- `rust/examples/u7_refusal.rs`: the same sequence on the Rust `Shard` API in process; the crash is dropping the
  shard with the withdraw still in the user-space WAL buffer.

Run: `python3 repro.py cxx BUILD/snc_server`, `python3 repro.py rust rust/target/release/snc_rs_server`,
`cd rust && cargo run --release --example u7_refusal`. Output of three runs each: [output.txt](output.txt).

## Result (ran 2026-12-11, cloud container, at 0948576)

| Target | P1 withdraw 50 | P2 conflict | P3 default read | P4 undurable read | Recovered | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| C++ `snc_server --shards 1` | `E_APP INSUFFICIENT_FUNDS` at once | `E_VERSION_CONFLICT` version 2 at once | withheld | balance 0, durable=0 | balance 100, version 1 | **violation, 3/3** |
| Rust `snc_rs_server` | withheld | withheld | withheld | withheld | balance 100, version 1 | no violation, 3/3 |
| Rust `Shard` API | `App 1` released (`ready` = Ok) | `VersionConflict` version 2 released | pending | (not probed) | balance 100, version 1 | **violation** |

- P3 is the control: a default read waits for durability in both engines, so the freeze really held W back.
- P4 shows W was applied in memory and not durable (C++).
- The Rust server shows nothing because its shard thread commits the whole batch before it answers anything, and
  the commit itself blocks on the frozen filesystem: the probes are never executed before the crash. That is a
  property of the lock-step loop (D-8), not of the refusal rule; the library API shows the rule is the same as C++.

Limits: one shard, one host, a crash at the moment of the freeze (all completed writes durable), no replication.
The window is real without a freeze: in C++ a refusal is answered while the earlier write waits for its group commit
(50 us timer plus the device's write latency); the freeze only makes it deterministic.
