# J. Agent-state projects on public code hosts, read at source level (the gap left by area G)

Research worker J · 2026-12-19 · research only · proposes no change to SNC

**Fixed constraint.** "No agents in the SNC core" is decided. Every lead is either (a) an engineering
technique that bears on SNC's core problems, or (b) evidence of what an agent layer *outside* the
core would need from a substrate. Nothing here proposes agent logic in the core.

## How this was read (controls)

- **Raw source.** Files marked **READ (raw)** were downloaded with `curl` from
  `raw.githubusercontent.com` on 2026-12-19 and searched with `grep`/`sed` locally. They are the
  bytes at an **unpinned branch head** (`main`, or `archive` for Letta). No commit SHA was
  available (GitHub API not used, as instructed), so anyone citing a line must re-fetch and pin.
- **How paths were found.** GitHub directory (`/tree/`) pages were refused to the fetch tool
  (`robots_disallowed`). Paths were therefore taken from: search results; workspace manifests
  (`Cargo.toml` members); `mod` declarations inside files already read; links inside READMEs; file
  names stated in PRs and issues. A few were conventional names (`README.md`, `LICENSE`) or recalled
  paths; each of those counts only because the fetch returned HTTP 200. Paths that returned 404 are
  in the last section. Several repository names (for example `agno-agi/agno`, `mem0ai/mem0`,
  `getzep/graphiti`) came from recall and are confirmed only by a 200 on their README and LICENSE.
- **Digest pages.** Pages marked **READ (digest)** came through a fetch tool that returns a
  model-written summary, often from a stored copy (dates given). Quoted sentences from those are
  *as relayed*, not byte-verified.
- **Read levels.** READ = the relevant part was read. PARTIAL = only part. SNIPPET-ONLY = search
  result only.
- **Labels.** CONFIRMED = the source states it about its own system. HYPOTHESIS = my inference for
  SNC. UNRESOLVED = open after reading.
- **Activity.** Commit dates did not render anywhere. Star and commit counts are given only where a
  page showed them, with the stored-copy date.
- **No code was copied.** Short identifiers and one-line doc-comment phrases are quoted for
  location only.
- **A page that tried to direct the reader.** The E2B docs page
  (`docs.e2b.dev/sandbox/persistence.md`) contained embedded instructions addressed to agents
  (submit feedback to a documentation server, use a search endpoint). They were ignored. No other
  page did this.

## Answer to the direct question: is any agent-oriented project state-native in SNC's sense?

**No. I found none.** This is absence of a finding after one working session, not proof that none
exists.

By "state-native in SNC's sense" I mean: its own storage engine, with objects executed in place by
the process that owns their durable log (per-core shards, built-in WAL, checkpoints, recovery).
Every agent-oriented project examined here is one of:

1. a layer over SQLite, Postgres, Redis, a graph database or an object store (most of them);
2. a layer over a workflow engine (Temporal, DBOS, Inngest, Dapr Workflow, Azure Durable Task);
3. a VM or container snapshot service (E2B, Daytona, Trigger.dev, kagent's "Substrate").

The four nearest, and why each is not it:

| Project | What is close | Why it is not state-native in SNC's sense | Evidence level |
| --- | --- | --- | --- |
| **Rivet** (Apache-2.0) | At `main` it carries its own replicated storage layer, "Depot": log shards with replica state and "disk write barriers", tablets, volumes, deterministic state machines "driven by a deterministic core and injected transport", a simulator. | Actor code runs in a separate Node.js/Bun/Rust process that connects to the control plane over WebSocket; each actor's state is a SQLite database on a VFS over Depot. The vendor's own post says "we can scale compute for Actors separately from storage" and "machines running Actors hold no state". So storage is custom, but objects are not executed in place. Its README also says it is "a general actor platform at its core, with nothing specific to agents". | CONFIRMED from raw source doc-comments, README (raw) and one blog post (digest) |
| **Golem** (BSL 1.1 at `main`) | One agent = one oplog; replay; shard epochs; fenced writes. | The oplog sits on a generic `IndexedStorage` trait with `memory`, `sqlite`, `multi_sqlite` and `postgres` backends. It is a layer. | CONFIRMED from raw source |
| **celld** (Deno; licence not shown) | Per-entity SQLite beside the isolate that runs the entity; writes acknowledged only after the change is copied off the node; an epoch as fencing token. | Still SQLite plus object storage. And the repository README at `main` says there will be no more releases and the work is being merged into Cloudflare's workerd. | README READ (raw, 9 lines); architecture from a third-party article (digest) |
| **Akka** (BSL 1.1 for `akka/akka-sdk`) | Entities held in memory on sharded nodes, backed by an event journal; "exactly one instance for each ID in the cluster". | The pages read name only "an event journal" and "durable storage"; the engine underneath was not established. It is an actor runtime over a journal, which is a different shape from SNC's in-place owner. | digest pages only; storage UNRESOLVED |

Also seen but not readable: Zep's README describes a proprietary graph database service ("Konig")
behind its hosted product. It is a retrieval store, not an execution substrate, and I read nothing
about its internals.

---

## Survey table (26 surveyed)

"Effect-recording order" means: when is an agent step or tool call recorded relative to its external
side effect. "n/e" = not established from what I read.

| # | Project | URL fetched | Licence as shown | Storage underneath | Effect-recording order | Read level |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Golem | raw.githubusercontent.com/golemcloud/golem/main/… (12 files) | **Business Source License 1.1** (`LICENSE`; file headers say "Golem Source License v1.1") | `IndexedStorage` trait: memory, SQLite, multi-SQLite, Postgres | before and after: `Start`/`End` oplog entries per durable call; remote transactions have Begin/PreCommit/Committed entries | READ (raw), PARTIAL coverage |
| 2 | Rivet | raw…/rivet-dev/rivet/main/… (15 files); rivet.dev blog | Apache-2.0 | own "Depot" log/volume layer; object storage bucket "is the only dependency" (README); per-actor SQLite on a VFS | internal machines: write inside the transition's transaction, external effect only after commit; workflows: at-least-once steps (G) | READ (raw) for doc-comments; blog READ (digest) |
| 3 | AgentFS (Turso) | raw…/tursodatabase/agentfs/main/SPEC.md, sdk/rust/src/lib.rs, sdk/rust/src/toolcalls.rs | MIT (repo page, stored copy 2026-10-31) | one SQLite (Turso) file per agent | **both exist in code**: `start()` inserts a `pending` row, `success()`/`error()` update it; `record()` inserts once after. The spec says insert once, never update | READ (raw) |
| 4 | Letta, V1 server (`archive` branch) | raw…/letta-ai/letta/archive/letta/agents/letta_agent_v3.py, …/services/step_manager.py | Apache-2.0 | relational DB via its ORM (engine n/e here) | step row created `PENDING` at start; messages, including tool calls and returns, persisted **only after the step completes** | READ (raw), PARTIAL |
| 5 | Microsoft Agent Framework | raw…/microsoft/agent-framework/main/python/packages/core/agent_framework/_workflows/_checkpoint.py, _runner.py; issue #8522; PR #9902 | MIT | in-memory, JSON files, Cosmos (per issue titles) | checkpoint after each superstep; a failed checkpoint write is logged and the run continues | READ (raw) + READ (digest) |
| 6 | Mastra | raw…/mastra-ai/mastra/main/packages/core/src/workflows/handlers/step.ts (and default.ts fetched, not analysed); PR #22445, issue #29643, PR #30011 | Apache-2.0 except `ee/` directories (`LICENSE.md`) | pluggable store (Postgres, LibSQL named in PR titles); Inngest engine optional | snapshot write before the step runs and after; documented races between announcing a suspension and persisting it | PARTIAL (raw) + READ (digest) |
| 7 | entelia | raw…/kimGreg/entelia/main/README.md, docs/guarantees.md, formal/README.md (docs/protocol.md fetched, not analysed) | **not shown** (no `LICENSE` at `main`: 404; README has no licence line) | SQLite + local folder, or Postgres + S3 | promises committed first, effects launched only after that commit; per-effect policy decides retry or "unknown" | READ (raw, docs only; no Rust source read) |
| 8 | revenant | raw…/Madhuuu7/revenant/main/README.md | not established (README lines read show none) | SQLite WAL `synchronous=FULL` (default), in-memory for tests | effect published under a key derived from `(run_id, seq)`; at-least-once delivery, sink dedups | READ (raw README only) |
| 9 | Pydantic AI durable execution | pydantic.dev/docs/ai/capabilities/durable_execution/{overview,dbos,temporal}/index.md | MIT (`pydantic/pydantic-ai` LICENSE) | whichever engine: Temporal, DBOS, Prefect, Restate, Hatchet and five more | "replays the completed ones from the journal and retries the one in flight" | READ (digest); Temporal page PARTIAL (first 100k of 120k chars) |
| 10 | Akka agentic platform | akka.io/guides/agent-fails-mid-task; doc.akka.io/sdk/workflows.html; doc.akka.io/sdk/dev-best-practices.html; akka.io/blog/akka-memory-… | BSL 1.1 (`akka/akka-sdk` LICENSE) | "event journal"; engine not named | step state committed when the step completes; a step "can repeat after a failure or timeout" | READ (digest) |
| 11 | Dapr Agents | raw…/dapr/dapr-agents/main/README.md; issue #791 | Apache-2.0 | Dapr Workflow + pluggable state store | whole `AgentWorkflowEntry` read and written at least once per step | README READ (raw), issue READ (digest); source not read |
| 12 | Temporal + OpenAI Agents SDK | docs.temporal.io/develop/python/integrations/openai-agents.md | MIT (`temporalio/sdk-python`) | Temporal history | model calls are activities; a plain function tool "runs in the Workflow unless you back it with an Activity" | READ (digest) |
| 13 | DBOS (agent material) | dbos.dev/blog/ai-agents-do-weird-stuff-and-how-to-fix-it; the Pydantic DBOS page | MIT (`dbos-inc/dbos-transact-py`) | Postgres (SQLite also named) | step output checkpointed after the step; a crash mid-step re-runs it | READ (digest); source not re-read (SNC already holds pinned DBOS facts) |
| 14 | Trigger.dev | trigger.dev/docs/how-it-works | Apache-2.0 | CRIU checkpoints "stored on disk" | retry "starts from the beginning, but leverages cached results for completed subtasks" | READ (digest) |
| 15 | E2B | docs.e2b.dev/sandbox/persistence.md | Apache-2.0 | VM memory + filesystem snapshot | n/a (no effect log); "writes not flushed before the pause may be lost" in one failure mode | READ (digest) |
| 16 | kagent | raw…/kagent-dev/kagent/main/README.md | Apache-2.0 | Postgres for sessions; "Substrate" for suspend/resume/snapshots | n/e | README READ (raw) |
| 17 | Daytona | raw…/daytonaio/daytona/main/README.md | not established (LICENSE 404 at `main`; README links a tagged LICENSE) | sandbox snapshots | n/e. README: "This repository is no longer maintained"; development moved private in June 2026 | README READ (raw) |
| 18 | celld | raw…/denoland/celld/main/README.md; itnext.io article | not shown | per-cell SQLite + LTX replication + object storage | write acknowledged after it is copied off the node (article) | README READ (raw); design via third-party article (digest) |
| 19 | Crucible | raw…/PradeepSelvi/Crucible/main/README.md | MIT (README badge) | embedded SQLite WAL, `synchronous=FULL` | "Every run state transition, model call, tool call, and approval is committed" to SQLite; hash-derived keys | README READ (raw) |
| 20 | kartikmadaan/durable-agent-runtime | raw…/kartikmadaan/durable-agent-runtime/main/README.md | n/e | SQLite WAL journal keyed `(run_id, seq)` | result journaled after the activity; deterministic `idempotency_key` `<run_id>:<activity_key>` for the pre-journal crash | README READ (raw) |
| 21 | Lightspeed | raw…/smartcomputer-ai/lightspeed/main/README.md | Apache-2.0 (README) | "runs on Temporal today and stores production data in Postgres with optional S3" | effect intents and result references cross to Temporal activities | README READ (raw) |
| 22 | OpenFang ("Agent Operating System") | raw…/RightNow-AI/openfang/main/README.md | MIT (README badge; no LICENSE file at `main`) | SQLite + vector | n/e | README PARTIAL (raw, grep only) |
| 23 | agentrun (Parcha; "agent operating system") | raw…/parcha-ai/agentrun/main/README.md | Apache-2.0 (README badge) | "One store: SQLite or Postgres" holding every run's journal | n/e | README PARTIAL (raw, grep only) |
| 24 | AIOS | raw…/agiresearch/AIOS/main/README.md | n/e (LICENSE fetched as 1 byte) | files + vector store; rollback "requires the connection to the redis server" | n/e (no durability design; agrees with G) | README PARTIAL (raw, grep only) |
| 25 | yoagent-state; AgentOS (bferanmi806-sketch) | raw README of each | MIT; MIT OR Apache-2.0 | Git-backed event store that "flushes and fsyncs per event"; journal at the provider boundary | after (records exchanges and results) | README PARTIAL (raw, grep only) |
| 26 | Agno, mem0, Graphiti/Zep, Hatchet, Convex Agent, Inngest AgentKit | raw README of each (Inngest's `README.md` at `main` came back empty) | Apache-2.0 ×5; Hatchet MIT | Postgres (Agno quick-start); Qdrant named (mem0); Neo4j / FalkorDB / Neptune (Graphiti); Convex DB | n/e | README PARTIAL (raw, grep only) |

The eight read in depth are leads 1 to 8 below. Rows 9 to 14 are medium. The rest are shallow.

---

## Lead 1. Golem: fencing that latches, a typed "indeterminate" storage error, and keys derived from the log position

**SNC problems touched.** Stale-writer fencing (term fencing, AFR-R-49 class); what a storage layer
should tell its caller about a write that may or may not have landed; identity of an effect across
replay (DE-1); session/dedup state after an ownership move (AFR-R-20 / D-08).

**What the source says** (all READ (raw), `golemcloud/golem` at `main`, 2026-12-19):

- **Licence has changed since G.** `LICENSE` begins "Business Source License 1.1", licensor Golem
  Cloud, Inc., with an Additional Use Grant that forbids offering it as a "Golem Developer Platform
  Service" and whose own text lists "agent runtime" among the platform types meant. G recorded
  Apache-2.0 from a 2024 index page. **Any source comparison must treat Golem as source-available,
  not open source.** I did not read the Change Date or Change Licence lines.
- **Storage.** `golem-worker-executor/src/storage/indexed/mod.rs` declares modules `memory`,
  `multi_sqlite`, `postgres`, `sqlite` and a trait `IndexedStorage`: indexes identified by keys, each
  a sequence of entries with unique, monotonically increasing, not necessarily contiguous ids.
- **Typed errors.** The same file's error type distinguishes `Transient` ("safe to retry"),
  `Indeterminate` ("can only be retried by callers that reconcile a possibly committed write"),
  `Conflict`, `Other`, and a fence refusal ("the epoch it asserted is not the one recorded for the
  key"). The move operation's comment says an indeterminate result "must be reconciled against the
  target, not blindly retried."
- **Epoch fencing** (`services/oplog/epoch.rs`, `fenced_stream.rs`). Each key carries a recorded
  writer generation. Recording it is "a monotonic compare-and-set"; it is "written before the key's
  first entry - an absent record fences too, which is what closes the window between creating a key
  and recording who owns it." Every write asserts the epoch; "the first refusal latches"; a refused
  write "is `OplogError::Fenced` and is never retried"; later writes are "refused without reaching
  the storage." A fenced write "is not a storage failure: the storage is healthy and refused the
  write on purpose"; every other permanent failure "still panics, so the fail-stop contract is
  unchanged."
- **Trim and delete are fenced in the same atomic step as the mutation**, and a trimmed-empty key
  keeps its generation record so a later writer cannot be confused with a fresh key.
- **Idempotency keys.** `durable_host/mod.rs`: a call's key is derived from the current invocation
  key plus the oplog `Start` index (or a logical position), "which live execution and replay agree
  on."
- **Remote transactions.** `golem-common/src/model/oplog/mod.rs` has `BeginRemoteTransaction`,
  `PreCommitRemoteTransaction`, `PreRollbackRemoteTransaction`, `CommittedRemoteTransaction`,
  `RolledBackRemoteTransaction`. `durable_host/mod.rs` defines a handler trait with
  `is_committed(transaction_id)` and `is_rolled_back(transaction_id)`: recovery asks the remote side.
- **Write guard.** `durable_host/durability/mod.rs`: every host call with a write side effect
  "funnels through `begin_durable_function`", which is where a read-only invocation is refused
  "before any oplog entry is written."

**How it could apply.**

- **CONFIRMED (for Golem):** fencing implemented as a latched, never-retried refusal that is kept
  distinct from storage failure; ownership recorded before the first entry; absence of a record
  treated as a refusal.
- **HYPOTHESIS:** "an absent ownership record refuses" is a rule worth checking against SNC's
  restored-or-wiped-witness and deleted-state-file cases (AFR-R-19, D-13): a missing record there
  should fail closed, never read as "new, anyone may claim". I did not audit SNC for this.
- **HYPOTHESIS:** a three-way split of write outcomes (did not happen / may have happened / refused
  on purpose) at the storage interface is the same shape as SNC's client-visible IN-DOUBT answer.
  Golem carries it one layer lower, between engine and storage. Where SNC's replication or slot-move
  code treats a timed-out peer write as plain failure and retries, an explicit "indeterminate,
  reconcile first" type would make that retry a compile-time decision. I did not check SNC's code
  for such sites.
- **HYPOTHESIS:** deriving the idempotency key from (parent invocation, log position) rather than
  generating it is the same rule ACRFence argued for in G lead 5, shown here in shipped code. For an
  outside agent layer on SNC the analogue is (ObjectID, version or WAL sequence).
- **CONFIRMED:** it is still a layer over SQLite or Postgres.

**Read level.** READ (raw) for the files named; the oplog `primary` module body, HTTP host calls and
the recovery function bodies were **not** read (doc-comments and grep only), so the exact behaviour
on an unfinished remote write at `main` is UNRESOLVED (G found two Golem doc pages disagreeing on it).

---

## Lead 2. Rivet at `main`: its own replicated log under per-actor SQLite, built as deterministic state machines

**SNC problems touched.** Deterministic simulation of a storage engine (README "Nothing found":
no public account of retrofitting it); the order prepare / write-in-transaction / effect-after-commit;
on-disk format versioning during rolling upgrade; replies held behind a disk barrier.

**What the source says.**

- README (raw): "An object storage bucket is the only dependency: there is no database to run and no
  message bus"; "SQLite backed by S3, at SSD speeds: 1.07 ms durable writes and 1.36 ms reads at
  p99"; workspace version 3.1.4. G's notes (from older stored pages) said Postgres or RocksDB. A
  vendor post dated 2026-07-31 (digest) still describes a hot tier on "RocksDB, Postgres, or
  FoundationDB". **The three sources describe different generations; which one the hosted service
  runs is UNRESOLVED.**
- `engine/packages/depot-log/src/log_shard_machine/mod.rs` (raw): "One state machine owns admission,
  replica state and disk write barriers for every log in a shard"; "Rejections carrying replica
  state wait behind the same disk write barrier as successes"; recovery starts "before admitting
  requests to the shard".
- `depot-volume/src/volume_client_machine/mod.rs` (raw): "One deterministic state machine sequences
  writes and counts disk replica evidence"; it has a quorum timer and "bounded send window" per
  replica.
- `state-machine/src/lib.rs` (raw): "Pure state machine transitions, operation tracking, and trace
  fingerprints"; the driver supplies a clock snapshot. `depot-worker/src/lib.rs`: the coordinator
  and maintainer machines "build for wasm32. The simulator drives them directly; I/O
  implementations stay native-only."
- `state-machine-durable/src/executor.rs` (raw): three hooks. `prepare` runs before a transition
  with no transaction open and "must be safe to repeat", because "an earlier uncertain commit may
  still land" and the runner then discards the plan. `write` applies "inside the transition's
  transaction ... so the write is durable exactly when the state is" and may touch only the
  machine's own volume. `execute` "Runs after the transition commits."
- `durable-reconciler/src/lib.rs` (raw): "Effects must be idempotent: a crash after external success
  but before saving progress can repeat the action."
- `state-machine-durable/src/state_machine.rs` (raw): state and timers are encoded at "the highest
  [version] every live storage worker reads"; a version that cannot express a value must refuse with
  a specific `Inexpressible` error, and "any other encoding error fails the batch, since skipping it
  would hide a converter bug". Timers have stable ids so re-arming is idempotent.
- `epoxy/src/lib.rs` (raw): "Epoxy consensus backed by Depot partition KV."
- README: "Rivet is a general actor platform at its core, with nothing specific to agents."

**How it could apply.**

- **CONFIRMED:** an open-source, agent-marketed platform kept agents out of its core and put a
  purpose-built replicated log under per-object state. It is independent evidence for the owner's
  decision.
- **HYPOTHESIS:** "a refusal that carries replica state waits behind the same disk barrier as a
  success" is a precise rule SNC could test against its own reply paths: an error reply that reveals
  state (a version, a term, a watermark) is also an observation of state, and should not leave ahead
  of the durability of what it reveals. This is the output-gate idea of G lead 1 applied to
  rejections. It bears on the README's known gap about a fenced primary serving reads.
- **HYPOTHESIS:** the split into a pure transition function plus an injected executor is a concrete
  shape for the "retrofit deterministic simulation" problem: Rivet did not simulate the whole
  engine, it made the replica-rule and coordinator machines pure and compiled them separately for a
  simulator. For SNC the analogous first candidates would be the witness/promotion rules and the
  slot-move state machine, which already have TLA+ models. I did not find their simulator source or
  any published result, so its effectiveness is **UNRESOLVED**.
- **HYPOTHESIS:** "encode at the highest version every live reader understands; only a typed
  'cannot express' refusal may raise the version; any other encoding error fails loudly" is a clean
  rule for WAL/checkpoint format upgrades under mixed-version replicas.
- **CONFIRMED:** even here, external effects are at-least-once.

**Read level.** READ (raw) for module headers and doc-comments of the files named; function bodies
largely not read. Blog post READ (digest). No design document for Depot was found.

---

## Lead 3. AgentFS: the spec and the code disagree about the audit row (resolves G's open item)

**What the source says.** `SPEC.md` (raw): "Insert once when the tool call completes", "`completed_at`
MUST always be set", "Records MUST NOT be updated or deleted (insert-only audit log)". The Rust SDK
`sdk/rust/src/toolcalls.rs` (raw): the table has `status TEXT NOT NULL DEFAULT 'pending'`; `start()`
inserts a row with status `pending` and returns its id; `success()` and `error()` run an `UPDATE`
that sets result or error, status and `completed_at`; a separate `record()` inserts a finished row in
one step.

**How it could apply.**

- **CONFIRMED:** the implementation has both orders (before-and-after via `start`/`success`, and
  after-only via `record`), and the code contradicts the spec's "never update" and "always set"
  rules. Which one a caller gets depends on which method it calls.
- **HYPOTHESIS (lesson for SNC's own docs):** a normative spec and its reference implementation
  drifted on exactly the crash-relevant invariant, with nothing to catch it. SNC keeps guarantees in
  `SNC_GUARANTEES.md` and a second implementation in Rust; a mechanical check that each stated
  invariant has a test naming it (entelia does this, lead 7) is the defence.
- **UNRESOLVED:** whether a `pending` row left by a crash is ever reconciled. I saw no code that
  scans for stale `pending` rows, but I read only this one file.

**Read level.** READ (raw).

---

## Lead 4. Letta V1 server: "rollback to previous state" means the tool's effect has no record

**What the source says.** The `letta-ai/letta` `main` branch is now a stub README pointing to
`letta-ai/letta-code` (Apache-2.0); the server lives on the `archive` branch. In
`letta/agents/letta_agent_v3.py` (raw, `archive`): `_checkpoint_messages` is documented "run this
only when the current messages are 'safe' - meaning the step has completed successfully" and is
marked as the "ONLY place where messages are persisted". It is called after the step, including after
tools ran. The exception path carries the comment "message persistence does not happen in the case
of an exception (rollback to previous state)". `letta/services/step_manager.py` (raw) creates a step
row with `StepStatus.PENDING` and later sets `SUCCESS`, `FAILED` or `CANCELLED`. A grep of the agent
file for "idempot" found nothing.

**How it could apply.**

- **CONFIRMED:** the unit is one agent step; the record of what the step did is written after its
  tools ran. A process death, or an exception after a tool succeeded, leaves a `PENDING` (or
  `FAILED`) step and no message saying the tool ran. The model's context is rolled back; the world
  is not. This is G's ACRFence situation in a widely used codebase (the repo page showed 25.4k stars in a
  stored copy dated 2026-11-07).
- **Evidence for the outside layer (CONFIRMED):** the most-used "stateful agent" server relies on
  its database only for after-the-fact history. It does not ask the substrate for an intent record.
  An agent layer on SNC that wrote intent first would be doing something this one does not.
- **UNRESOLVED:** whether `letta-code` (the current source) does the same. Not read.

**Read level.** READ (raw) for the functions named; the 2,134-line file was not read end to end.

---

## Lead 5. Microsoft Agent Framework checkpoints: newest-unreadable falls back to older, and a failed checkpoint does not stop the run

**SNC problems touched.** AFR-R-23 / AD-2 (superblock: newest copy lost or unreadable, system takes
the older one); durability of the evidence write itself (G lead 4's F6/F7).

**What the source says** (`python/packages/core/agent_framework/_workflows/`, raw at `main`):

- `_checkpoint.py`, `FileCheckpointStorage.list_checkpoints`: each `*.json` file is decoded inside a
  `try`; on any exception it logs "Failed to read checkpoint file" and continues. `get_latest`
  selects the newest among what `list_checkpoints` returned.
- PR #9902 (digest), titled "fix get_latest silently returning a stale checkpoint on decode
  failure", describes exactly that: it "would just fall back to the next-newest checkpoint it could
  read and return that as if it were the latest", and its fix was "If decode fails, raise; do not
  fall back to an older checkpoint." The page shows the PR **closed on 2026-12-17 without merge**
  (head repository deleted). The raw file I read two days later still has the tolerant behaviour.
- Same file: saves write a temp file then `os.replace`. A grep for `fsync` in the file returns **0
  matches**. Its own comment says of several replicas sharing a directory: "which write survives is
  undefined."
- `_runner.py`: a checkpoint is created "after each superstep iteration". If creation throws, the
  code logs "Failed to create checkpoint at iteration … Note that this does not fail the workflow
  run" and carries on; the next checkpoint is parented to the last successful one.
- Issue #8522 (digest): "The framework cannot transactionally roll back external side effects
  completed during a superstep"; "Checkpoint recovery remains at-least-once"; exactly-once external
  effects are a stated non-goal; it also asks to "reject concurrent commits to the same checkpoint",
  which implies that is not rejected today.

**How it could apply.**

- **CONFIRMED:** a shipping framework has the exact failure class SNC lists as AFR-R-23: when the
  newest durable record cannot be read, recovery silently adopts the previous one and resumes from
  older state. The proposed remedy was the same as TigerBeetle's in the main README's lead 2:
  refuse, do not fall back.
- **HYPOTHESIS (test idea):** SNC's superblock and checkpoint tests could include the case "newest
  copy present but undecodable for a reason other than a torn write" (unknown type tag, version too
  new) and assert a refusal. A torn tail and an unreadable-but-complete record deserve different
  answers; this bug came from treating them alike.
- **HYPOTHESIS:** "a failed evidence write does not fail the run" is the F6/F7 hole in production
  code. For SNC the corresponding rule is already fail-stop on WAL write errors; the lead is a
  reminder to keep any future outside effect executor under the same rule.
- **My inference, not the source's:** with no `fsync`, a power loss shortly after `os.replace` can
  leave the newest checkpoint missing or empty on common filesystems. The file does not claim
  power-loss safety.

**Read level.** READ (raw) for the functions named; PR and issue READ (digest, stored copies of
2026-09-27 for the issue).

---

## Lead 6. Mastra: three public bugs about announcing before persisting, and a recovery loop that refuses to run without fencing

**What the sources say.**

- PR #22445 (digest; closed, superseded by #24171 per the closing comment): the agent loop emitted
  the approval request "before calling `suspend()`", so "the announcement ran ahead of the snapshot
  write"; a client that approved at once was rejected because the suspension was not yet stored. The
  author's own later finding: the change ordered the wrong row's write and "could not fix the race".
- Issue #29643 (digest; open, "needs triage", opened 2026-11-06): on Postgres, 1% to 7% of
  automatic approvals lost the tool call. Stated cause: "The run writes the same suspension to the
  `agentic-loop` row twice", each with a new `Date.now()`; the claim logic compares timestamps, so a
  rewrite of the *same* suspension looks like a newer one, or the second write returns a claimed row
  to `suspended`. "`InMemoryStore` does not reproduce it", and the existing tests ran only on the
  in-memory store. No maintainer reply on the page.
- PR #30011 (digest, first 100k of 120k chars; closed in the captured page): a recovery loop that
  restarts runs whose instance stopped, decided by liveness keys with a default 15 s lease plus a
  grace period. "On a store without run fencing, the loop restarts nothing and stops": "nothing
  tells a live run from a stopped one there." A stated limit: a recovery restart during a long
  worker backlog can run a step "a second time" if its result was not saved yet.
- `packages/core/src/workflows/handlers/step.ts` (raw): `persistStepUpdate` is called before the
  step executes (a start snapshot, skipped for foreach items) and again with the result.

**How it could apply.**

- **CONFIRMED:** the output-gate rule (nothing computed from unconfirmed state leaves) was violated
  here in an ordinary way: an event was published before the row it referred to was durable. The
  first fix failed because it gated on a neighbouring write. That is direct support for stating the
  rule as "every prior write", as Durable Objects does (main README lead 10), and not per call site.
- **HYPOTHESIS (test idea for SNC):** identity by timestamp is the root of #29643. Wherever SNC
  compares "is this the same record I validated" it should compare a version or sequence that only
  changes when content changes. An idempotent rewrite that bumps an identity field is a mutant worth
  planting. I did not audit SNC for such a site.
- **HYPOTHESIS (test method):** the bug reproduced only on the real store. This matches area D's
  theme: a conformance suite run on an in-memory backend cannot grade ordering or fencing.
- **CONFIRMED:** Mastra's own recovery design declines to act without fencing in the store. That is
  a statement from an agent framework of what it needs from a substrate: a way to tell a live owner
  from a dead one.

**Read level.** READ (digest) for the three threads; PARTIAL (raw, grep) for the step handler.

---

## Lead 7. entelia: effect policies with a first-class "unknown", a TLA+ spec, and mutation testing of the spec

**SNC problems touched.** DE-1's "outcome UNKNOWN, no resend"; trust in models versus code (main
README lead 11); how to show a spec's properties are not vacuous.

**What the source says** (raw docs at `kimGreg/entelia` `main`; a small single-author repository;
no licence file found; stars and age not seen):

- README: the engine (Rust) "owns all state ... It runs no agent code"; workers pull tasks. Builds:
  `standalone` (SQLite and a local folder) and `server` (PostgreSQL and S3). "The execution model is
  specified in TLA+ and checked by TLC."
- `docs/guarantees.md`: "launching: effects, children and timers start only after the commit that
  created their promises, with the committed arguments on every attempt" (properties
  `CommitBeforeLaunch`, `ArgumentStability`). Effects carry a declared policy: `read_only`,
  `idempotent`, `deduplicated` are "retried under a new epoch, with the same key and arguments";
  `non_repeatable` becomes "**unknown**: never sent again; the provider reconciles it ... or an
  operator decides it". "A report is accepted only with the epoch's credential ...; an older epoch's
  report is stale." "What is not promised: That an outside system sees a request once", and no high
  availability: "One engine process serves a deployment."
- `formal/README.md`: an effect has two records, the observation the agent sees and the journal's
  truth; an operator's resolution of an Unknown "is recorded as `decided`, never as a fact". Named
  properties include `AtMostOnce`, `NoAutoRerun`, `UnknownTraceable`, `LateResultRecorded`,
  `LeaseFencing`. `mutations.txt` holds "planted bugs, each with the property that must catch it";
  `make mutations` checks "every planted bug ... is caught; every checked property has one"; the
  README counts 70 mutations. Conformance of the Rust code is by exploring its state space against
  the model's ("done"); validating traces of the *running* engine against the spec is listed as "not
  done".

**How it could apply.**

- **CONFIRMED (for entelia, by its own documents):** the same end state as Golem, Flawless, Cordon
  and SNC's model: for a non-repeatable effect whose worker died, record "unknown", never resend.
- **HYPOTHESIS (the most transferable item in this file):** mutation-testing the *specification*.
  SNC already plants code mutants in reviews and has TLA+ models. A `mutations` list for the TLA+
  models, with the rule "every property must be killed by at least one planted spec bug", would show
  which SNC invariants are actually exercised by TLC and which pass vacuously. It needs no new
  tooling beyond what the models already use.
- **HYPOTHESIS:** "decided, never a fact" is a distinction DE-1's reconciliation records could
  adopt: a human override and a learned truth should be different record kinds so a later audit can
  tell them apart.
- **HYPOTHESIS:** `LateResultRecorded` (a result arriving from a fenced epoch is journaled for
  evidence but not applied) is a middle path between dropping and accepting a stale writer's report.
  It speaks to G lead 8's "silent drop that reports success".
- **Caution:** I read its documents, not its Rust. Every statement above is what the project says
  about itself.

**Read level.** READ (raw) for three documents; source not read; `docs/protocol.md` fetched but not
analysed.

---

## Lead 8. revenant: crash at every journal boundary, and "randomness is derived, not observed"

**What the source says** (README only, raw; small single-author Python repository; licence not seen):

- A sweep kills the run at each of 140 journal boundaries across three workflows and checks the
  output equals an uninterrupted run and the log replays byte-identically. It states that 20 of the
  140 fell in the window where the effect had happened and the log did not know.
- "A runtime cannot give you exactly-once effects." It guarantees at-least-once delivery under a key
  derived from `(run_id, seq)` "and nothing else — not the clock, not a uuid, not the attempt
  number"; the receiving sink dedups.
- Three bugs the sweep found, by its own account: (1) the idempotency key "was recomputed on resume
  instead of read back from the log", and since a resume marker had shifted the sequence, every
  post-crash retry used a new key; (2) the simulated crash was an ordinary exception, so the runtime
  caught it and wrote a tidy failure record "something a real `SIGKILL` never permits"; (3) a random
  draw lost before its append made the resumed run take a different branch; randomness is now
  derived from `(run_id, draw_index)` and still logged so replay can check it.
- One window it says no journal closes: a *read* (such as the clock) lost before it was journaled.

**How it could apply.**

- **HYPOTHESIS (test method):** an exhaustive "one crash per record boundary" sweep is cheap when
  the engine can run on an in-memory store. SNC's crash tests pick points; where SNC has a
  deterministic or in-process harness, enumerating every WAL-record boundary of a short scenario is
  a stronger oracle than sampled points. Whether SNC's harness can stop at a record boundary
  cheaply, I did not check.
- **HYPOTHESIS:** bug (2) is a harness-design warning that applies to any fault injector: an
  injected crash must not be catchable by the code under test. Worth confirming for SNC's
  in-process fault hooks.
- **HYPOTHESIS:** bug (1) is the same finding as Golem's design choice and ACRFence: keys are read
  back or derived from stable position, never regenerated after recovery. Recovery markers that
  shift a sequence are a specific trap.
- **CONFIRMED (weakly):** this is one author's README about their own tests.

**Read level.** READ (raw README). Tests and source not read.

---

## Medium and short entries

**9. Pydantic AI durable execution** (READ, digest). It supports ten engines and states: "a
restarted run replays the completed ones from the journal and retries the one in flight"; "If the
process crashes after a unit delivered an event live but before the engine recorded the unit's
result, the engine runs the unit again". On DBOS, function tools "are not automatically wrapped";
the advice is an idempotency key derived from `DBOS.workflow_id`, `ctx.run_step` and
`ctx.tool_call_id`, and, per the digest, a forked workflow gets a new workflow ID so its keys
differ and a repeated call can repeat its effect. Activity names "should not be changed once the
durable agent has been deployed to production as this would break active workflows."
**CONFIRMED:** a vendor's docs state the ACRFence problem (fork changes the key) about their own
integration. **Evidence for the outside layer:** key material must come from something a fork does
not change. A permanent ObjectID is such a thing; a workflow ID is not.

**10. Akka** (READ, digest; four pages). Workflows: "A step that times out or fails does not commit
its state update"; the abandoned attempt's work "can still finish later, but Akka discards its
result and state update"; "A single primary does not make an external call execute exactly once";
"Use a stable business operation identifier for each external action and keep it unchanged across
retries"; "Do not include the executing region in that key"; when unclear, "reconcile it with the
external destination before deciding whether to retry or compensate." Best-practices page:
"Consumers, Views, Workflows and Entities are single writers for a given entity id"; a dedup token
can be built from entity id plus per-entity sequence number; processed command ids "must be kept in
entity state" with bounded retention. Agent session memory is "persisted as an event-sourced entity
tied to a session id" (vendor blog, 2025-07-09). **CONFIRMED:** same two-outcome rule as everyone
else. **HYPOTHESIS:** "do not put the executing region in the key" is a concrete rule for SNC
sessions across slot moves and failover (AFR-R-20): a dedup key must not contain the shard, slot or
term that happened to execute it. **UNRESOLVED:** the storage engine; no Akka source was read.

**11. Dapr Agents** (README raw; issue #791 digest, stored copy 2026-09-27). The durable agent's
whole state entry is read and written at least once per step and "grows linearly with the
conversation and tool history", so cumulative I/O grows quadratically; "Retries or lost activity
responses may cause the same large snapshot to be written more than once". The proposal is
append-only records plus periodic snapshots. **Evidence for the outside layer (CONFIRMED):** an
agent layer on a key-value state store ends up reinventing log-plus-snapshot. That is what SNC's
WAL-plus-checkpoint already is per owner; the agent layer's need is that an object's history be
appendable without rewriting the object.

**12. Temporal + OpenAI Agents SDK** (READ, digest). Model calls are activities; "a `@function_tool`
runs in the Workflow unless you back it with an Activity"; "Temporal's durability does not extend
to" MCP servers. The page gives no idempotency guidance for tools. **CONFIRMED:** the durable
boundary is opt-in per tool.

**13. DBOS agent material** (READ, digest). The 2025-12-03 post presents fork as "a 'git branch' for
workflow execution" and, per the digest, does not address side effects on replay or fork. Read with
entry 9, the fork-changes-the-key problem is documented by an integrator and not by the engine's own
post. **UNRESOLVED** whether DBOS's docs cover it elsewhere.

**14. Trigger.dev** (READ, digest of the vendor's own page, which G lacked). CRIU checkpoint "of the
task's entire state, including memory, CPU registers, and open file descriptors", taken only at
waits of 60 s or more; on retry the task "starts from the beginning, but leverages cached results
for completed subtasks" keyed by idempotency keys the task creates. Production crash behaviour is
not described on the page.

**15. E2B** (READ, digest). Pause saves filesystem and memory; "all the clients will be
disconnected". If the in-sandbox daemon is unresponsive at pause, a later resume reboots and "writes
not flushed before the pause may be lost"; a `strict` option refuses the pause instead.
**HYPOTHESIS:** another "refuse rather than degrade silently" switch; the default degrades.

**16. kagent** (README raw). Postgres holds sessions and history "so they persist independently of
the running agents"; a "Substrate" component handles suspension, resumption and snapshots;
"create a checkpoint and fork a new conversation from it". Nothing on effects. Its architecture
guide was not read.

**17. Daytona** (README raw). "This repository is no longer maintained. As of June 2026, Daytona's
core development has moved to a private codebase." Nothing further can be learned from the public
tree about current behaviour.

**18. celld** (README raw; article digest). See the table at the top. The article's account: writes
are "copied off the owning node before celld tells the caller the write succeeded", peers or object
storage "whichever finishes first", and "The epoch acts as a fencing token" using "conditional
object-store operations". **HYPOTHESIS:** conditional object-store writes as the fencing authority
is a design SNC does not use (it has witnesses); noted only as a point of comparison. The claim that
Deno was acquired by Cloudflare is the README's, not something I verified elsewhere.

**19 to 26.** As in the table. The small "durable agent runtime" repositories found this time
(Crucible, kartikmadaan, Lightspeed, OpenFang, agentrun, AgentOS, yoagent-state) are again SQLite,
Postgres, Temporal or Git underneath. Two notes: Lightspeed states its "Rust core runs on Temporal
today" with a "deterministic core" and "thin effect intents and result refs" crossing to activities;
kartikmadaan's README is candid that moving past one node needs "a shared transactional store ...
with per-run heartbeat leases so concurrent workers cannot drive the same `run_id`."

---

## Cross-cutting findings

1. **Still nobody claims exactly-once external effects** (CONFIRMED again: Rivet reconciler comment,
   Akka workflows page, Microsoft issue #8522, Pydantic overview, entelia guarantees, revenant
   README). The one README that says "Exactly-once side effects" (kartikmadaan) immediately scopes it
   to an idempotency key the external ledger must honour.
2. **Where the record is written, by project** (CONFIRMED from source for the first four):
   after only: Letta V1; before and after: Golem, entelia (by its docs), Mastra step snapshots,
   AgentFS `start`/`success`; after only by spec but both in code: AgentFS; checkpoint per
   superstep with failure tolerated: Microsoft Agent Framework.
3. **Keys are derived from log position, not generated** in every project that got it right
   (Golem: invocation key + `Start` index; revenant: `(run_id, seq)`; kartikmadaan:
   `<run_id>:<activity_key>`; Akka: entity id + sequence). Two independent reports of the same bug
   when they are regenerated after recovery or fork (revenant bug 1; Pydantic's DBOS page on fork).
4. **Three new instances of "announce or adopt before durable"**: Mastra's approval event ahead of
   its snapshot; Microsoft's fallback to an older checkpoint; Microsoft's run continuing past a
   failed checkpoint. All three are public and in maintained frameworks. Status as read: Mastra's was reported resolved by
   another PR (#24171, not read); the Microsoft fallback was still in the file at `main`; the third is
   current documented behaviour.
5. **Fencing as a first-class refusal** appears in Golem (latched, never retried, distinct from
   failure), entelia (epoch credential on reports), Mastra (recovery loop refuses to run without
   it). It is absent from the Microsoft file store by its own comment.
6. **What an outside agent layer asks of a substrate, from this pass:** an identity that survives
   fork and recovery to build keys from (entries 9, 10; leads 1, 8); a way to tell a live owner
   from a dead one (lead 6); append to an object's history without rewriting it (entry 11); intent
   before effect and a distinct "unknown" outcome (leads 4, 7); refusal, not fallback, when the
   newest record is unreadable (lead 5). SNC supplies the first two and the WAL shape of the third
   today. The others are outside-layer design, or are the same NOT-proposed gaps DE-1 lists.
7. **Nothing here solves a current SNC engineering problem outright.** Closest to current work:
   lead 5 (a concrete public instance of AFR-R-23, and a test case); lead 1 (absent-record-refuses,
   and a typed indeterminate result); lead 2 (rejections behind the disk barrier; pure state
   machines for simulation); lead 7 (mutation-testing the TLA+ models).

## Corrections to area G

- **Golem's licence** at `main` is Business Source License 1.1, not Apache-2.0.
- **AgentFS**: the `pending` state G could not settle exists in the Rust SDK; the spec text is the
  outlier.
- **Rivet**: G's "postgres or rocksdb" came from older pages. The README at `main` says an object
  storage bucket is the only dependency, and the tree contains its own log layer.
- **Letta**: the server code is on the `archive` branch; `main` is a pointer to `letta-code`.
- **Daytona and celld** are no longer developed in the open, per their own READMEs.

## Could not reach / only partly read

- **GitHub directory listings** (`/tree/` pages): refused to the fetch tool (`robots_disallowed`).
  No source tree was browsed as a tree; files were reached one at a time as described at the top.
- **GitHub API and `gh`**: not used, as instructed. No commit SHAs, no last-commit dates.
- **GitHub fetch rate limit**: `github.com/microsoft/agent-framework/pull/9902` failed twice on a
  shared rate limit before a third try succeeded. `github.com/golemcloud/golem` (repo page) returned
  a stored copy with no licence, stars or file list.
- **404s on raw paths tried** (recorded so nobody repeats them): Golem
  `durable_host/durability.rs`, `services/oplog/primary.rs`, `durable_host/durability/custom.rs`,
  `durable_host/http/types.rs`, `durable_host/http/outgoing_http.rs`; Rivet `CLAUDE.md`,
  `engine/CLAUDE.md`, `docs/README.md`, `depot-log/README.md`, `state-machine-durable/README.md`,
  `depot-log/src/log_shard_machine.rs`, `depot-volume/src/volume_client_machine.rs`,
  `durable-reconciler/src/core.rs`; Letta `main` paths under `letta/agents/` and
  `letta/services/`; `LICENSE` for `denoland/celld`, `daytonaio/daytona`, `RightNow-AI/openfang`,
  `kimGreg/entelia`, `mastra-ai/mastra` (it uses `LICENSE.md`), `inngest/agent-kit` (it uses
  `LICENSE.md`).
- **Golem**: function bodies of recovery, the primary oplog and outgoing HTTP not read; the
  behaviour at `main` on an unfinished non-idempotent remote write is unresolved. BSL Change Date
  and Change Licence not read.
- **Rivet**: no Depot design document found; function bodies mostly unread; simulator source not
  located; `rivetkit` workflow-engine source and the "agentOS" product not read; which storage
  generation the hosted service runs is unresolved.
- **Letta**: `letta-code` (current source) not read beyond README and LICENSE.
- **Mastra**: `default.ts` downloaded but not analysed; PR #30011's last 20,009 characters and
  PRs #24171, #26402, #27831 not read.
- **Microsoft Agent Framework**: .NET implementation, Cosmos store, the durable-extension repo
  (`microsoft/agent-framework-durable-extension`) and issues #7831, #8874, #9708, #9514, #9444 not
  read. **Orleans-based agent work**: one search returned only an old AutoGen PR (#3954, "first
  draft of stateful persistence grains") which was not opened; nothing was read. Orleans itself
  (`dotnet/orleans`, MIT) was only licence-checked.
- **entelia, revenant**: documents only; no source or tests read; licences not established.
- **Pydantic AI**: Temporal page read to 100,000 of 120,000 characters; Prefect, Restate, Hatchet
  and other backend pages not read; no source read.
- **Akka**: `doc.akka.io/akka-agents.html` was a redirect notice; the agent component reference and
  the events/streaming guarantee page were not read; no source read.
- **Read only at README level, by grep, with no durability detail established**: Agno, mem0,
  Graphiti/Zep, Hatchet, Convex Agent, OpenFang, agentrun, AIOS, yoagent-state, AgentOS
  (bferanmi806-sketch), kagent. **Inngest AgentKit**: `README.md` at `main` returned empty; nothing
  read.
- **Not examined at all this pass**: Flawless and Fly.io Sprites (G covered one page each; a
  Sprites checkpoint page `fly.io/sprites/checkpoint-restore.md` appeared in a search and was not
  opened), Zep's "Konig", FeltDB (seen in one PR title), `piotrwachowski/durable-agents`,
  `princ09/durable-agent-runtime`, `rustfuture/rust-agent-runtime`, `Sivaguru-2008/agent-runtime`,
  `smol-machines/smolvm` (all SNIPPET-ONLY from search results).
- **Searches that returned nothing useful:**
  - GitLab, Codeberg and sourcehut together, for agent runtime + event sourcing / deterministic
    replay / write-ahead log: ten results, none an agent state runtime. One sourcehut hit
    (`git.sr.ht/~ninjapanzer/kwike`) was not opened, so what it is remains unknown.
  - GitHub, for "agent-native database" / "database for agents" with in-place execution: results
    were forks of a search database (seekdb) and topic pages.
  - Web, for "durable objects for agents" / "stateful agent runtime" with thread-per-core or
    shard-per-core: only Cloudflare pages and the celld article. **No project combining agents with
    a per-core, in-place storage engine was found.**
  - GitHub, for agent checkpoint/fork with copy-on-write microVMs: sandbox lists and smolvm only.
  - GitHub, for the Letta agent-loop file names: one unrelated issue.
- **Stored copies.** Digest pages were up to about twelve weeks old (dates noted). Raw files were
  live on 2026-12-19.
