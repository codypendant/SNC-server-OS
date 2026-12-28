# SNC project vision

**Proposed for discussion · 28 December 2026 · Cody and Codex**

> SNC is a computing platform for building applications that remember, recover and continue.

Imagine a player buying a rare item just as a server fails. When the player reconnects, can the game explain what happened to the payment and the item? Can it safely finish the purchase without charging twice? How much of that work does every game studio have to build again?

Our proposal is to make **persistent, executable objects** the unit developers work with. An object has a stable identity, an owner responsible for executing its operations and a defined recovery contract. A developer asks the object to perform an operation. SNC should make clear what ran, what became durable, what can safely be retried and what still needs investigation.

The opportunity is to reduce how much failure recovery and coordination each application must implement. The test of that idea is whether a team can ship and operate a real application more simply while preserving its guarantees.

## What this document decides

This is a product hypothesis and an engineering assessment. It records the discussion for Fable, Duet and Cody. The [Rust build plan](RUST_BUILD_PLAN.md), [guarantees register](SNC_GUARANTEES.md) and owner decisions govern implementation. The [direction decision](handoff/DIRECTION_Owner_Decisions_20261207.md) keeps new product commitments subject to demand validation or a further owner decision. The [demand check](DEMAND_CHECK_PREREG.md) has its own proposed criteria. No application build, SDK, deployment, hardware run or change of default engine is authorized here.

## Where we stand

The C++ prototype has exercised the idea through cross-shard operations, checkpoint recovery, client sessions, two-node replication, witness decisions, promotion and slot movement. Its most valuable contribution may be the failure cases it exposed. A restart can race a late disk write. A retry can apply an operation twice. A restored authority can forget which IDs it issued. Two implementations can agree on the same mistake. The written contract and independent fault tests matter alongside differential testing.

The parallel Rust implementation is built from the specification. At the [Stage 1 review](https://github.com/codypendant/SNC-server-OS/pull/804) of engine baseline `9531eca7`, a single Rust node could run 1–256 shards, obtain ID blocks from a named authority, execute operations in memory or on disk, and recover from the write-ahead log (WAL). The team checked cross-shard ordering, slow clients, shutdown and the ability of C++ to open Rust data and continue minting IDs. The reviewed list had 249 Stage 1 behaviors, with 150 marked yes, 74 partial and 25 no. Those are categories with different explanations, not a percentage of the transition completed. Codex approved the revision 4 report. Owner decisions remain separate.

**A durability result worth carrying forward.** In [run 52371910667](https://github.com/codypendant/SNC-server-OS/actions/runs/52371910667/job/161990031530), all 20 replay points preserved acknowledged writes with the intact engine. Removing the WAL sync caused loss at all 20. At nine points no accounts survived. This shows that the test could catch that omission under the VM's allocation conditions. Prewritten segments may behave differently. Physical power loss and reused segments deserve separate evidence.

| Area | Assessment and remaining question |
|---|---|
| Architecture, identity and execution | A credible working foundation. Can an application team use it without understanding shard internals? |
| Durability and recovery | Stronger failure evidence. Lost log segments can still go unnoticed (AFR-R-64). |
| Replication and failover | Substantial C++ prototype experience. Rust still needs the full pair and cluster stages. |
| Performance | Specific encouraging results. The advantage for a complete Rust application remains unmeasured. |
| Developer experience and adoption | Early. We need evidence from developers and operators outside the engine team. |
| Production readiness | Experimental. No production or real-money recommendation follows from this review. |

## The application model we want to test

Today a service may coordinate application code, a cache, database transactions, an outbox, a broker and workers. After a crash the developer must reconcile which pieces completed. With SNC, the application should be able to put an operation beside the state it changes and rely on documented execution, ordering and persistence rules.

Illustrative calls for a future developer interface, with no commitment to syntax or shipped features:

```rust
player.purchase_item(item_id);
account.transfer(recipient, amount);
server.allocate_resources(cpu, memory);
agent.resume_task(task_id);
```

A purchase spanning two owners needs an explicit transfer or workflow protocol. A recorded provisioning request cannot prove a remote provider created a VPS. A recorded agent decision cannot prove the owner authorized it. The interface should expose those distinctions, including an unknown outcome after a lost reply. An application must be able to reconcile a result before repeating an irreversible operation.

| Proposed layer | Responsibility |
|---|---|
| Applications | Games, infrastructure controllers, agents and transaction services own the domain rules. |
| Developer platform | A Rust SDK, object definitions, schema evolution, operation contracts, tooling and bindings make the runtime usable. |
| Rust runtime | Schedule work by ownership, persist state, recover it and progressively add replication and movement. |
| Operating environment | Linux, storage, networking and hardware supply the execution environment. Revisit a custom kernel only when a measured requirement warrants it. |

## Where to try SNC

The ranking below is a judgment about fit and access to realistic workloads. It does not measure market demand or throughput.

| Opportunity | Why it fits | Proposed priority |
|---|---|---|
| Multiplayer games, MMOs and digital economies | Persistent players, inventories, guilds, currency, housing, markets, quests and crafting jobs | First controlled proving ground |
| VPS and game-server management | Reservations, entitlements and provisioning jobs with explicit recovery steps | First candidate for a practical shadow deployment |
| Long-lived AI agents | Recoverable tasks, authority, budgets, memory, tool outcomes and provenance | Long-term flagship hypothesis |
| Durable workflows | Jobs that must resume after interruption and explain their progress | High, shared with the controller and agent cases |
| IoT and digital twins | Independent devices with persistent state and command histories | Explore once the object model is usable |
| Financial transaction systems | Ledgers, wallets, balances, settlement and reconciliation | Longer term, with independent validation, audit and compliance work |
| Telecommunications control planes | Persistent configuration and coordinated changes across devices | Longer term |
| Reporting and analytics | Broad scans and ad hoc joins exercise different strengths | Low priority. Evaluate an export path if customers need one. |

### Three reference applications

**1. Persistent multiplayer economy.** A small Monsters Evolved experiment could model purchases, transfers, trades and offline crafting. Keep frame-sensitive simulation, rendering and physics separate. Kill the server after debit, after item delivery and before the reply. Replay the same request and verify the currency totals, unique item ownership and a recoverable purchase history. Compare the repair code and operator work against an equivalent database-backed game. A full MMO can wait.

**2. Game-server provisioning.** Cory's hosting platform is a candidate for a conversation, with no customer commitment implied. A player orders a Minecraft server. The controller reserves capacity, provisions the VPS, records the provider ID, installs the game and schedules backups. A crash just after the provider accepted the request is the critical case. Reconcile against the provider using a stable operation ID before retrying. Track duplicate allocations, stranded reservations, incorrect entitlements and manual repairs.

Start with synthetic events. With operator agreement, replay a sanitized event stream in shadow mode beside the existing database. Keep the existing system authoritative. Disable live provisioning, billing and customer-facing actions in the shadow system. Compare decisions and recovery histories before considering any live responsibility.

**3. Persistent AI agent.** Resume a long project on another host with the same task history, evidence, budgets, permissions and pending approvals. Record the inputs, tool versions, decisions, actions and results needed to explain what happened. Test a crash after an external tool acted but before its response was recorded. A recovered agent must reconcile the action and honor revoked approval. Explicit owner confirmation on a trusted device could bind sensitive actions to their precise scope. Keep enforcement outside model-generated text and minimize retained sensitive data. The key measure is whether an operator can establish what ran, under whose authority, and what remains uncertain.

## Engineering sequence

1. **Stage 2 — durable state.** Resolve recovery of C++ flushes larger than Rust's 2 MiB end-of-log window and distinguish intentional WAL reclaim from missing files before implementation. Then cover atomic groups, checkpoints, recovery, reclaim, spares, pacing and shard-count changes. Exercise both directions of directory handoff and repeat failure tests with reused storage.
2. **Stage 3 — complete the single node.** Sessions, retry handling, indexes, transfers, follow-up intake, authority rebind, backup and restore make this the proposed point for meaningful application trials. During core work, collect developer requirements and sketch the first application on paper. Keep product implementation subject to the demand decision.
3. **Stage 4 — replicated pairs.** Finish Rust replication, seeding, catch-up, leases, failover, two-copy behavior, witnesses and TLS. Recheck mixed-engine outcomes, including AFR-R-25, before relying on retries across a failover.
4. **Stage 5 — clusters.** Demonstrate ownership transfer, cross-node exchange and crash recovery during movement. Check that no object disappears or is served by two groups.

Keep the known C++ shutdown hang visible as its own issue. A forced kill can discard writes answered as APPLIED. Distinguish APPLIED from DURABLE in every example and benchmark. Keep the large queued-reply disconnect (AFR-R-63) in client testing.

### Developer experience

The first usability milestone should be a developer defining an object, changing its schema, running an operation locally, interrupting it, and explaining the recovered result without engine-team help. Start with a Rust API and reproducible local environment. Assess migrations, debugging, tracing, operator inspection, backup and restore before widening the interface. Python and TypeScript bindings and an administrative dashboard are candidates once the semantics are stable.

## How we will judge the idea

The [existing direction work](DIRECTION_COMPARISON_REPORT.md) constrains the claims we can make. AR-1 found no additional correctness guarantee over its small DBOS baseline within scope. [Track A](../bench/results/dc1-tracka/COUNTED_RESULT.md) supported neither product direction. [B1](handoff/TRACK_B_B1_Closure_Record.md) was qualified narrow on a frozen C++ workload against PostgreSQL. [B2](handoff/TRACK_B_B2_Codex_PR244_Review.md) left both pair comparisons unresolved. None establishes a general advantage for Rust or demand for a product.

For proposed R640 and R740xd trials, select baselines per workload. Consider PostgreSQL for transactions and an outbox, Redis or Garnet for suitable object workloads, and Restate for durable workflows. Match durability, acknowledgement, retry and failure semantics. Report unmatched configurations separately. Freeze commit IDs, hardware, workloads, fault schedules and decision criteria before counted runs.

| Question | Evidence to collect |
|---|---|
| Can it sustain the workload? | Throughput at a declared latency target, p99 and p99.9 latency, CPU time, memory per million objects and storage write amplification |
| Can it recover correctly? | Acknowledged writes preserved, duplicate effects, invariant violations, recovery time to correct service and time to reconcile uncertain outcomes |
| Is it simpler to build? | Time to first working example, custom retry and repair code, components operated, migration effort and debugging time |
| Is it simpler to run? | Manual interventions, backup and restore drills, observability gaps, incident diagnosis and cost at matched service levels |
| Will anyone adopt it? | Interviews against the demand criteria, willingness to trial, measured pain in the existing system and a reason to switch |

If a competent baseline handles the same failures with comparable effort and cost, narrow the proposed product or stop that application track. If a smaller library delivers the benefit, evaluate that before committing to an operating system. Possible delivery models include an embedded engine, self-hosted server, dedicated operating environment and eventually a managed service.

## Questions for review

- **Fable** — Which single-node capability is still missing for the smallest economy or provisioning trial? What can we learn without expanding the Rust build?
- **Duet** — Which crash or retry could make each demonstration appear correct while losing state or repeating an external effect? Which baseline would most seriously challenge it?
- **Cody** — Which problem can we observe with a real developer first, and what evidence would justify a product commitment?

The largest strategic risk is spending years perfecting the engine before discovering whether developers want to use it. Keep the engineering discipline that exposed the failures. Bring the application questions into the discussion now.
