# SNC: State-Native Compute

SNC is a research project. It asks whether persistent application objects can
be directly executable state: objects addressed by stable 128-bit ObjectIDs,
owned by per-core shards on minimal Linux, and changed in place through
`execute(ObjectID, op, args)`, with the WAL, checkpoints and recovery built in.

The code here is an **experimental C++ prototype**. It is the behavioral
reference for the project, not a product. The production implementation is
planned to be **Rust-native**
([SNC-ADR-RUST-001](docs/adr/SNC-ADR-RUST-001.md)), built in parallel and
checked against this prototype by differential testing, not translated from
it. Performance advantages are treated as hypotheses until measured against
competent alternatives.

## Status

**What the prototype does** (details and deviations in [docs/STATUS.md](docs/STATUS.md)):

- stable ObjectIDs, shard-per-core ownership on pinned native workers, local
  and cross-shard execution, a shard-local secondary index;
- per-shard WAL with group commit over io_uring, fuzzy checkpoints, crash
  recovery, recovery onto a different shard count;
- an owner-aware TCP front end, cross-shard transfers as durable follow-ups,
  client sessions with deduplicated retries;
- two-node replication with promotion, term fencing, standby reads under a
  lease, and failover decided by a majority of witnesses (replicated Paxos);
- slot moves between replication groups; checkpoint backpressure.

**Evidence, and its limits.** Most of this is covered by unit, crash-injection
and end-to-end tests (CI below), and some by real-machine runs.
[docs/EVIDENCE.md](docs/EVIDENCE.md) maps each contract (R01-R14) to its
evidence; none is classed STRONG. Early microbenchmarks
([docs/BENCHMARKS.md](docs/BENCHMARKS.md), [docs/CONVENTIONAL.md](docs/CONVENTIONAL.md))
ran on development VMs and are not like-for-like comparisons with other
systems; they support no general performance claim.

**Known gaps** (not fixed; see STATUS, EVIDENCE and [docs/REPLICATION.md](docs/REPLICATION.md)):

- media corruption in the middle of a WAL segment is treated as a torn tail,
  so acknowledged writes after it can be lost;
- a fenced primary can still serve reads that skip the durability wait;
- replication covers two nodes only; ports use mutual TLS 1.3 only when
  started with `--tls-dir` (AFR-D-07 slices S1-S3, PRs 332, 344 and 357;
  [design](docs/PORT_AUTHENTICATION_DESIGN.md)), and without it every listener
  and dial is loopback only;
- behavior on power loss with volatile device caches is not verified;
- no timers, cancellation, external-effect executor, backup/restore or
  multi-object snapshots.

[SNC project vision](docs/PROJECT_VISION.md) proposes three applications for testing the platform and describes how to judge them. It leaves the existing direction decisions in effect.

**Where the project is now.** The direction question (full OS, agent runtime,
SDK or a hybrid) was tested against evidence
([plan](docs/DIRECTION_COMPARISON_PLAN.md)). No direction is supported yet, and
none is decided.

- **AR-1** (an agent runtime built on PostgreSQL and DBOS) ended **NARROW**:
  within its scope SNC showed no correctness guarantee beyond plain DBOS with a
  small amount of added code. It did not test the state-native substrate.
  [Report](experiments/ar1/results/G3_REPORT.md).
- **Track A** (observable guarantees of an SNC agent arm against DBOS, Restate,
  Temporal and LangGraph) was accepted as **row 1**, "neither product
  direction, on this evidence".
  [Result](bench/results/dc1-tracka/COUNTED_RESULT.md).
- **Track B, B2** (durable messaging between entities, one server, frozen
  [criteria](bench/results/dc1-trackb/CRITERIA.md)): SNC settled 39,132 ops/s
  within the 10 ms p99 target and, after a kill, recovered 1M accounts and
  settled again in 1.745 s. Restate failed at 2,500 ops/s, the lowest rate
  tried, and the PostgreSQL outbox's capacity is unresolved (5,000 passed,
  10,000 failed). Neither baseline had an established B2 capacity, so neither
  had a recovery run to compare. **Both pair verdicts are UNRESOLVED**; no PASS, FAIL or
  NARROW is established
  ([review](docs/handoff/TRACK_B_B2_Codex_PR244_Review.md)).
- **Track B, B1** (durable object execution against PostgreSQL) was resumed
  by the owner on 2026-12-10
  ([record](docs/handoff/TRACK_B_B1_Resume_Owner_Decision.md)) and closed on
  2026-12-13 as **QUALIFIED NARROW**: on the frozen C++ build `25316b6`, SNC
  Profile A reached 214,323 ops/s against PostgreSQL 18's 20,885 at 0%
  transfers (10.26x) and 106,576 against 11,325 at 20% (9.41x). The frozen
  PostgreSQL rule caps the outcome at NARROW, and at 20% the confirmation
  windows differed (120 s for SNC, 133 s for PostgreSQL). The result covers
  this one comparison only
  ([closure record](docs/handoff/TRACK_B_B1_Closure_Record.md)).

The [direction assessment](docs/DIRECTION_COMPARISON_REPORT.md) (PROPOSED)
reads this as no basis yet for an implementation commitment. The owner
decisions of 2026-12-07
([record](docs/handoff/DIRECTION_Owner_Decisions_20261207.md)): new
implementation work is paused until a time-boxed demand check reports, and
that check is approved in principle, with its criteria
([DEMAND_CHECK_PREREG.md](docs/DEMAND_CHECK_PREREG.md)) still PROPOSED. The
code, evidence and research stay as they are. On 2026-12-10 the owner lifted
that pause for B1 and for one ground-up Rust core slice; the demand check is
unchanged.

**Rust.** The Rust-native production build is accepted in the ADR above. On
2026-12-10 the owner authorized a ground-up Rust core ahead of the readiness
review ([record](docs/handoff/RUST_Slice1_Owner_Decision.md)). [rust/](rust)
holds the server, the witness and `snc_ctl`, built in five accepted stages and
checked against the C++ engine by differential tests and by the same process
tests; its open items are in [rust/README.md](rust/README.md). Whether it
becomes the default is decided by the gates of
[docs/RUST_DEFAULT_PLAN.md](docs/RUST_DEFAULT_PLAN.md). The Rust/C++
[comparison plan](docs/RUST_CXX_COMPARISON_PLAN.md) is merged as PROPOSED, and
its R-0 storage fault tests merged as PR 331; each further increment waits for
the owner's authorization. The C++ prototype stays the
behavioral reference.

**Durability contract.** The AFR-001 work (`docs/AFR_001_*.md`, TLA+ models in
[spec/tla](spec/tla)) is docs and models, mostly proposed or conditionally
accepted, not frozen. It is contract-level work, not tied to the C++ code.

## Build and test

Linux, a C++20 compiler, CMake 3.20 or later, and Python 3 for the scripted
tests.

```sh
sudo apt install libmimalloc-dev libxxhash-dev liburing-dev
cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build -j
ctest --test-dir build -LE slow -j1 --output-on-failure   # what CI runs on every PR
ctest --test-dir build -j1 --output-on-failure            # full suite
```

Tests run serially because many start process clusters on random ports. CI
([docs/CI.md](docs/CI.md)) runs the fast tier on pull requests and the full
suite on `main` and nightly.

Sanitizer builds:

```sh
cmake -S . -B build-asan -DCMAKE_BUILD_TYPE=Debug -DCMAKE_CXX_FLAGS="-fsanitize=address,undefined"
cmake -S . -B build-tsan -DCMAKE_BUILD_TYPE=Debug -DCMAKE_CXX_FLAGS="-fsanitize=thread"
```

## Running it

```sh
# In-process locality benchmark; --data-dir makes every op durable.
./build/snc_bench --shards 4 --objects 1000000 --seconds 5 --remote 50
./build/snc_bench --objects 1000000 --seconds 5 --depth 256 --data-dir /tmp/snc-data

# Server with one port per shard, and an owner-routing client. Every node mints
# IDs only from lease blocks of the lease authority it names: for a single node,
# one snc_witness beside it (docs/AFR_LEASE_BLOCKS_FIRST_START.md).
./build/snc_witness --port 7500 --state /tmp/snc-authority.state --new-state 1 &
AUTH=$(./build/snc_ctl --control 127.0.0.1:7500 lease-authority)
./build/snc_server --cpus 0,1 --port 7400 --leases 127.0.0.1:7500 --lease-authority $AUTH &
./build/net_bench --cpus 2,3 --threads 2 --port 7400 --route owner
```

The same programs exist in Rust ([rust/README.md](rust/README.md)), with the same options and files. This puts them where
the commands of this page and of the operator documents find them (the benchmarks are C++ only):

```sh
cargo build --release --manifest-path rust/Cargo.toml
mkdir -p build-rust
for x in server witness ctl; do ln -sfn "$PWD/rust/target/release/snc_rs_$x" "build-rust/snc_$x"; done
```

Changing a running node, pair or cluster from one to the other and back: [docs/ENGINE_CHANGE.md](docs/ENGINE_CHANGE.md).

Flags and method: [docs/BENCHMARKS.md](docs/BENCHMARKS.md),
[docs/ROUTING.md](docs/ROUTING.md). Replication, witnesses and slot moves:
[docs/REPLICATION.md](docs/REPLICATION.md), [docs/CLUSTER.md](docs/CLUSTER.md),
[docs/MIGRATION.md](docs/MIGRATION.md).

## Where things are recorded

| What | Where |
| --- | --- |
| Specification (v0.1) | [docs/spec/](docs/spec/SNC_v0.1_Object_Execution_Specification.md) |
| Implementation status and spec deviations | [docs/STATUS.md](docs/STATUS.md) |
| Contracts and evidence map | [docs/EVIDENCE.md](docs/EVIDENCE.md), [docs/SNC_GUARANTEES.md](docs/SNC_GUARANTEES.md) |
| Architecture decisions | [docs/adr/](docs/adr/) |
| Reviews and owner decisions, filed verbatim | [docs/handoff/](docs/handoff/) |
| Experiment plans, criteria and results | [docs/DIRECTION_COMPARISON_PLAN.md](docs/DIRECTION_COMPARISON_PLAN.md), [bench/results/](bench/results/), [experiments/](experiments/) |
| Engineering principles | [docs/ENGINEERING_PRINCIPLES.md](docs/ENGINEERING_PRINCIPLES.md) |

A result is a result only under the criteria frozen before it ran; documents
marked PROPOSED decide nothing.

## Layout

| Path | Contents |
| --- | --- |
| `include/snc/` | Public headers: ObjectID, objects, slot map, registry, runtime, storage and wire formats, application API |
| `src/core/` | Shard execution, dispatch, allocator, storage, recovery |
| `src/native/` | Native runtime (pinned threads, SPSC ring mesh) |
| `src/net/` | TCP front end, wire protocol, owner-aware client |
| `src/seastar/` | Optional Seastar backend, kept as a measured comparison |
| `src/types/` | The `Account` benchmark type |
| `tools/` | `snc_server`, `snc_ctl`, `snc_witness`, control plane and HA |
| `tests/` | Unit, crash and end-to-end tests |
| `bench/` | Benchmarks, baselines, durability checks, lab harness, results |
| `experiments/` | AR-1 and Track A harnesses |
| `spec/tla/` | TLA+ models |
| `docs/` | Design notes, evidence, decisions |

## Third-party research material

The [Boruna replay fixture](experiments/boruna_replay/README.md) carries its own [MIT notice](experiments/boruna_replay/upstream/LICENSE). That notice covers the imported Boruna material only.

## Contributing

Work on SNC is coordinated through [AGENTS.md](AGENTS.md): the architecture
invariants, the change discipline (classify a change KEEP / REFINE /
RECONSIDER, test it, benchmark it, update STATUS) and the handoff log. Read it,
and docs/STATUS.md, before an architectural change.
