# Boruna replay experiment

Research only. See the [source review](../../docs/research/BORUNA_REFERENCE_REVIEW.md).
The owner requested a selective source import. The upstream directory is a licensed
test fixture, separate from the prose-only reference reviews in docs/research.
No SNC target links it. There is no checkout, submodule, Cargo dependency or network fetch in this experiment.

## Provenance

Upstream [escapeboy/boruna at 4477c6dd21ec18f724c20626160c725fd4d0d589](https://github.com/escapeboy/boruna/tree/4477c6dd21ec18f724c20626160c725fd4d0d589),
workspace 4.2.0. Copyright (c) 2026 Boruna Contributors. [MIT](upstream/LICENSE).
The two upstream files are unchanged. The Git blob IDs below refer to the original bytes.

| Local | Original | Git blob |
| --- | --- | --- |
| upstream/replay.rs | [crates/llmvm/src/replay.rs](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/crates/llmvm/src/replay.rs) | 01844712a275d732d076a177ab3c518c41db9ca3 |
| upstream/LICENSE | [LICENSE](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/LICENSE) | 91cb70b830d97f26881152530a1648a6bfe8cdee |

Keep the notice with copies. Review upstream changes, licenses and tests before updating.
The VM, policy engine, persistence store, providers and dependency tree are outside this import.
The Rust file uses boruna-bytecode, serde and serde_json. No dependency review for redistribution
of those components has been performed.

## Reproduction from this directory

```sh
git hash-object upstream/replay.rs upstream/LICENSE
python3 purchase.py
```

**Observed** with Python 3.12.16 and SQLite 3.55.0, both ordinary and optimized Python.
Each line gives the forced exit point, recovery without lookup, recovery with lookup,
a repeat lookup-enabled recovery, supplier sale count and a read-only policy comparison.

```text
before unknown unknown unknown sales 0 v13 requires approval
accepted unknown reconciled recorded sales 1 v13 requires approval
recorded recorded recorded recorded sales 1 v13 requires approval
```

This is an SNC-authored SQLite model. A child exits without cleanup at each boundary.
Separate database files model a local intent and an independent supplier commit.
Recovery has read-only supplier access. Absence is inconclusive. One exact receipt suffices
only under the simulated trusted lookup contract. This tests the model's branching logic,
not network delivery, power failure, a malicious supplier, concurrent recovery or SNC.
No purchase is sent. The ceiling comparison changes only the threshold.

## Optional Rust comparison (unrun here)

Use a disposable unpacked copy of the pinned upstream source with its Cargo.lock, a Rust
toolchain and dependencies already cached. No Git clone is required. Set BORUNA to the
absolute path of that scratch workspace. This runs a local integration test against the
imported module with upstream's actual bytecode types. It does not start an agent.

```sh
set -eu
tests="${BORUNA:?set BORUNA to the disposable upstream workspace}/crates/llmvm/tests"
cmp upstream/replay.rs "$BORUNA/crates/llmvm/src/replay.rs"
cmp upstream/LICENSE "$BORUNA/LICENSE"
test ! -e "$tests/snc_replay.rs"
mkdir -p "$tests"
mkdir "$tests/fixture"
cp upstream/replay.rs "$tests/fixture/replay.rs"
cp snc_replay.rs "$tests/snc_replay.rs"
cargo test --manifest-path "$BORUNA/Cargo.toml" --locked --offline -p boruna-vm --test snc_replay
```

Expected from source inspection only. Changing a guard while preserving the call
passes the call comparison and fails full comparison. The unchanged round trip passes.
This is a constructed event log, not evidence of how the CLI selects a comparison.
