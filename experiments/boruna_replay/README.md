# Boruna replay experiment

Research only. See the [source review](../../docs/research/BORUNA_REFERENCE_REVIEW.md).
See the [owner's one-off authorization](../../docs/handoff/BORUNA_Import_Owner_Decision.md). The upstream directory is a licensed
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

Always copy replay.rs and LICENSE together. The source is byte-identical, so its notice stays adjacent. Review upstream changes, licenses and tests before updating.
The VM, policy engine, persistence store, providers and dependency tree are outside this import.
The Rust file uses boruna-bytecode, serde and serde_json. No dependency review for redistribution
of those components has been performed.

## Reproduction from this directory

```sh
git hash-object upstream/replay.rs upstream/LICENSE
python3 -I purchase.py
```

**FACT — model only.** Python 3.12.16 and SQLite 3.55.0. The parent and each child
use isolated Python. Each case uses new databases. Columns after the name show the
outcome without lookup, then with lookup twice, then total supplier rows. Drift
is a single refusal before reconciliation.

```text
before unknown unknown unknown sales 0
accepted unknown reconciled recorded sales 1
8400 allowed under v12, approval required under v13
recorded recorded recorded recorded sales 1
duplicate unknown unknown unknown sales 2
conflict unknown unknown unknown sales 2
wrong_amount unknown unknown unknown sales 1
wrong_id unknown unknown unknown sales 1
drift refused sales 1
higher_limit unknown reconciled recorded sales 1
```

A child exits without cleanup before acceptance, after the supplier commit, or
after storing the receipt locally. The remaining cases start from the second exit
and inject changes before recovery. Duplicate sales, a matching sale alongside a
conflicting amount, a wrong amount alone and a wrong ID alone all stay unknown.
The drift case changes the saved v12 ceiling. Its check uses a known fixture tuple,
so it demonstrates detection of that change only. It provides no production integrity guarantee.

The read-only comparison evaluates a stored amount threshold, not a policy engine.
The v12 ceiling is 10,000. The accepted case introduces v13 at 5,000 and checks
5,000, 5,001 and 8,400. A separate control stores 9,000 for v13 and requires
8,400 to pass. Each scenario has its own history.

**Mutation check.** Eight independent one-edit variants failed under the same command.
Allowing multiple sales failed duplicate. Ignoring amount failed wrong_amount.
Selecting by ID or amount failed wrong_id. Removing the fixture check failed drift.
A fixed 5,000 threshold failed v12, inclusive comparison failed equality, unconditional
permission failed v13, and interpreting zero rows as not sold failed before.
Supplier writes are prevented by query_only during recovery. No blind retry was exercised.

Separate SQLite databases stand in for a local intent and a supplier. Lookup assumes
trusted receipts. The cases specify expected outcomes for a future comparison.
They do not measure performance or test network delivery, power failure, concurrent
recovery, a malicious supplier, SNC or Boruna. No purchase is sent.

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

[Duet's review](https://github.com/codypendant/SNC-server-OS/blob/0654e53efadfbbc104921424480ba55f6a184870/experiments/duet_review_r41_r45_fixes/REVIEW_PR455_42448782.md)
reports a pass with substitute bytecode types. The upstream-types result remains predicted. Changing a guard while preserving the call
passes the call comparison and fails full comparison. The unchanged round trip passes.
This is a constructed event log, not evidence of how the CLI selects a comparison.
