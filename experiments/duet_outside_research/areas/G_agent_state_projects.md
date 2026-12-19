# G. "Something like SNC, for agents": what those projects actually do

Research worker G · 2026-12-19 · research only · proposes no change to SNC

**Fixed constraint.** "No agents in the SNC core" is treated as decided. Every lead below is either
(a) an engineering technique that bears on SNC's core problems, or (b) evidence about what an agent
layer *outside* the core would ask of a substrate.

**How to read the labels.**

- Read level: **READ** = I fetched the page and the relevant part came back; **PARTIAL** = only part
  of the source came back; **SNIPPET-ONLY** = search result only, unverified.
- Application label: **CONFIRMED** = the source itself states it; **HYPOTHESIS** = my inference about
  SNC; **UNRESOLVED** = could not settle.
- **Important caveat on every "READ".** My fetch tool returns a page through a summarizing model, and
  several pages were served from a stored copy (dates noted where the tool gave one). Quoted sentences
  are as the tool relayed them. I did not see raw HTML. Anyone relying on a quote should re-open the URL.
- Stars and "last commit": GitHub's commit-date column did not render through the tool on any repo
  page. Where a star count is given it is what the page showed in the stored copy. Last-commit dates
  are therefore **not established** for any project here.
- No page tried to instruct me. Nothing was signed in to, and no code was copied.

**What SNC already has (not repeated here).** Boruna's two replay comparisons and SQLite CAS
(BORUNA_REFERENCE_REVIEW); DBOS, Restate, Temporal and LangGraph facts at pinned commits
(DIRECTION_COMPARISON_SOURCES); the disputed-purchase scenario and the intent / attempt / receipt /
reconciliation split (CORE_APPLICATION_MODEL); DE-1's thirteen cases and ten mutants
(DECISION_EVIDENCE_PREREG, parked). SNC's own documented gaps that these leads touch: no
external-effect executor, no timers, no multi-object snapshot, no version-pinned read, past versions
unreadable after checkpoint reclamation (README, DE-1 section 2).

---

## Summary table (16 surveyed)

| # | Project / paper | Kind | Licence (as read) | Unit of durable state | Read level |
| --- | --- | --- | --- | --- | --- |
| 1 | Cloudflare Durable Objects (output gates, SRS) and Agents SDK fibers | platform | proprietary service; docs public | one object + its SQLite DB | READ |
| 2 | Golem (durable Wasm agents, oplog) | runtime | Apache-2.0 (via a 2024 index page, see lead) | one agent/worker + its oplog | READ (docs + one source file) |
| 3 | LogAct (Meta, arXiv 2604.07988) | paper | paper only, no code link | one typed shared log per agent | READ |
| 4 | "Idempotency Is Not Recovery" (arXiv 2611.23353) | paper | CC BY-NC 4.0 paper; no code | action ledger entry | READ |
| 5 | ACRFence (arXiv 2603.20625) | paper/design | paper only | tool-boundary effect log | READ (author's post) + PARTIAL (abstract) |
| 6 | Atomix (arXiv 2602.14849, mpi-dsg/atomix) | paper + code | Apache-2.0 code; CC BY 4.0 paper | transaction with read/effect scopes | PARTIAL (appendix D not reached) |
| 7 | Cordon (arXiv 2606.17573) | paper | paper only | transaction: shadow state + effect outbox | PARTIAL (first 100k chars) |
| 8 | LangGraph checkpointer: two-writer fork | forum report | n/a | thread checkpoint chain | READ |
| 9 | AgentFS (Turso) | library | MIT | one SQLite file per agent | READ |
| 10 | Rivet Actors / Workflows | runtime | Apache-2.0 | actor + per-actor SQLite | READ (docs, README) |
| 11 | Flawless | runtime | not stated on page | workflow + side-effect log | READ (docs page) |
| 12 | Microsoft Agent Framework checkpoints / durable agents | framework | docs only read | workflow superstep checkpoint; session = durable entity | READ |
| 13 | Fly.io Sprites | platform | proprietary service | a VM filesystem rooted in object storage | READ |
| 14 | Hatchet, Convex Workflow, Inngest, Dapr Agents, Trigger.dev | engines | not established here | workflow journal / step record | READ, shallow |
| 15 | Letta, AIOS, SagaLLM | agent "OS"/memory | not established here | DB rows; in-process context | READ, shallow |
| 16 | Hobby "replayable agent runtime" repos (one read) | small repos | MIT (the one read) | hash-chained SQLite event log | READ (README) |

The six examined in depth are leads 1 to 6. Leads 7 to 10 are medium depth. The rest are short.

---

## Lead 1. Cloudflare Durable Objects: output gates, and what the Agents SDK does *not* promise

**SNC problem.** (i) Releasing an external effect only after the state change that authorizes it is
durable (SNC has durable follow-ups but no external-effect executor). (ii) Group commit without making
the application wait. (iii) A fenced primary that can still serve reads (a listed SNC gap).

**What the source says.**

- Output gate: after a storage write, "any new outgoing network messages will be held back until the
  write has completed"; on failure "the outgoing network messages will be discarded and replaced with
  errors". The gate covers outgoing `fetch()` requests as well as client responses: "those requests
  will be delayed from being sent until all prior writes are confirmed." Local code keeps running and
  does not wait.
- Input gate: while a storage operation is in flight, "no events shall be delivered to the object
  except for storage completion events."
- Writes issued without an intervening `await` are "automatically grouped together and stored
  atomically."
- SQLite-backed objects: each commit's change log goes to five followers; "Once at least three of these
  followers respond that they have received the change, SRS informs the application that the write is
  confirmed." Batches reach object storage every 10 s or 16 MB. On a write failure "the response will
  be replaced with an error and the Durable Object itself will restart."
- Failover fencing: a new instance may start only after at least three of five followers stop
  confirming writes for the old one (tool's paraphrase of the post).
- Point-in-time recovery for 30 days by keeping the change log and snapshots; a snapshot is taken when
  the log since the last one exceeds the database size.
- Agents SDK "fibers" (the agent layer on top): `runFiber()` registers a task row in the object's
  SQLite; `stash()` "writes to SQLite synchronously" and "Each call fully replaces the previous
  snapshot". After eviction "The original lambda is gone"; the SDK calls `onFiberRecovered` with only
  the name and snapshot, and the closure "cannot be replayed automatically". "No automatic retries".
  The page does not say whether effects after the last stash are repeated (the tool flagged that as
  its own inference).

**URLs and licence.**
https://blog.cloudflare.com/durable-objects-easy-fast-correct-choose-three ·
https://blog.cloudflare.com/sqlite-in-durable-objects ·
https://developers.cloudflare.com/agents/runtime/execution/durable-execution/index.md
Proprietary service; public blog and docs. workerd's own licence not checked.

**How it could apply.**

- **CONFIRMED (source states the technique):** an owner-side runtime can let the handler run ahead of
  durability and still be externally synchronous, by gating *everything that leaves the object* on the
  durability of *every prior write*. The same gate serves both replies and outbound effects.
- **HYPOTHESIS:** this is the cleanest prior statement of the rule an SNC external-effect executor
  would need: an effect leaves the shard only after the WAL group holding its intent is durable (and,
  under replication, acknowledged). SNC's group commit already holds acknowledgements; the same hold
  point could hold outbound effects. It says nothing about what happens when the effect was sent and
  the *result* was not recorded; that half needs leads 2 to 5.
- **HYPOTHESIS:** the "three of five stop confirming before a new instance starts" rule is a
  durability-quorum fence, comparable to SNC's witness majority. It does not by itself stop a cut-off
  old instance from *serving reads* of already-confirmed state; I found no statement either way, so it
  does not settle SNC's fenced-primary read gap. **UNRESOLVED.**
- **Evidence for the outside layer (CONFIRMED):** Cloudflare's own agent SDK, sitting on a substrate
  with output gates, still exposes only "snapshot plus a recovery hook". Exactly-once of the agent's
  own steps is left to the application. A strong substrate did not make the agent layer's recovery
  problem go away.

**Read level.** READ (three pages).

---

## Lead 2. Golem: an oplog where the *kind of host call* decides the recovery rule

**SNC problem.** Recording a decision/tool call relative to its external side effect; what recovery
does in the window between "sent" and "result recorded"; in-place code upgrade of a live durable
object.

**What the source says.**

- Concepts page: before an effect leaves, "the runtime records the intent in the durable log" and an
  idempotency key is attached; "When the response comes back, Golem commits the effect exactly once and
  takes a checkpoint." The page claims "Execution is exactly-once with deterministic recovery". It
  also says endpoints lacking idempotency need a façade the developer writes.
- Oplog source (golem-common 1.2.5, `model/oplog.rs`): each host call is classified `ReadLocal`,
  `WriteLocal`, `ReadRemote`, `WriteRemote` or `WriteRemoteBatched`. `BeginRemoteWrite` /
  `EndRemoteWrite` entries are used only when idempotence mode is off, and an unfinished remote write
  cannot be recovered. `BeginAtomicRegion` / `EndAtomicRegion`: entries after a begin with no matching
  end are skipped on recovery. `Jump` and `Revert` skip a recorded region. `PendingUpdate` /
  `SuccessfulUpdate` / `FailedUpdate` record version changes of a live worker; one update mode loads a
  snapshot into the new version.
- Durability guide: "Golem assumes that HTTP requests are idempotent by default." With idempotence
  disabled, "in case Golem cannot determine if the request was sent or not, it won't retry it but the
  worker will fail." Persistence levels `PersistNothing`, `PersistRemoteSideEffects`, `Smart`.
  `oplogCommit(n)` "will block until the oplog is committed to the specified number of replicas".
- Atomic-block how-to: "atomically is not an STM/transaction primitive"; on a crash inside a block
  "Recovery will re-execute the entire block from the start", so "any external effects performed before
  the crash will be performed again."
- **Discrepancy between two Golem pages (UNRESOLVED).** The durability guide says that in the default
  mode an indeterminate request is retried. The atomic-block how-to says that with idempotence `true`,
  on replay the earlier attempt "is assumed to have succeeded" and is not re-invoked. These may describe
  different cases (a recorded result versus an indeterminate one); I could not settle it from the docs.

**URLs and licence.**
https://learn.golem.cloud/concepts ·
https://learn.golem.cloud/go-language-guide/durability ·
https://learn.golem.cloud/v1.5/develop/durability ·
https://learn.golem.cloud/how-to-guides/rust/golem-atomic-block-rust ·
https://docs.rs/crate/golem-common/1.2.5/source/src/model/oplog.rs ·
https://awesome.ecosyste.ms/projects/github.com%2Fgolemcloud%2Fgolem (index page: Apache-2.0, Rust,
497 stars, but its data is dated 2024-10-29, so stale).
Licence Apache-2.0 per that index page only; the GitHub page itself did not render a licence for me.
**Recheck before any source comparison.**

**How it could apply.**

- **CONFIRMED:** Golem makes the ambiguous window an explicit, per-region developer choice with two
  outcomes: retry (declare the effect idempotent) or *fail the worker* (declare it not). There is no
  third "it just works" outcome, and the "exactly-once" on the concepts page depends on the remote side
  honouring an idempotency key.
- **HYPOTHESIS:** if SNC ever grows an external-effect executor, a small closed classification of
  effect kinds carried in the log record (local read, local write, remote read, remote write) is a
  cheap way to make recovery rules mechanical: remote reads may be re-run or replayed, remote writes
  need a begin/end pair and a declared policy. This fits SNC's style of explicit refusals (compare
  `E_VERSION_CONFLICT`): "unfinished remote write, not declared idempotent" becomes a visible state,
  not a silent retry.
- **HYPOTHESIS:** "begin marker with no end marker means skip the region on recovery" is a log-level
  way to make a multi-entry group all-or-nothing without a separate transaction table. SNC already has
  atomic WAL groups for one owner; this is only relevant if a group ever had to span several appends.
- **HYPOTHESIS:** `oplogCommit(n)` is a per-call durability level chosen by the application. SNC has
  durability classes at the contract level; a per-operation "wait for n replicas" knob is a design
  point SNC has so far not exposed. Not a recommendation.
- **Evidence for the outside layer (CONFIRMED):** Golem records live-upgrade attempts *in the object's
  own log*. An agent layer wants "which code version produced this decision" to be recoverable from
  the same record as the decision.

**Read level.** READ for the four docs pages and the one source file (doc comments as relayed). Storage
backends for the oplog: **not read** (the persistence page came back as a table of contents only).

---

## Lead 3. LogAct (Meta): an agent as a state machine playing a typed shared log

**SNC problem.** Crash-atomic decision records; approval that binds to the exact intent; which
components may be replicated state machines and which may not; single-writer fencing.

**What the source says.**

- "the log is the (logical) agent". Each agent has an "AgentBus": a linearizable, durable, append-only
  log with typed entries (intention, vote, commit, abort, result, mail, policy) and type-level access
  control.
- Order of records: the inference output and an extracted **intention** are appended first; **Voters**
  append votes; a **Decider** appends commit or abort; the **Executor** plays commits, runs the action
  and appends a **result**. An intention must be durably appended "along with a quorum of votes" before
  it is executed.
- Recovery by role: Driver, Voters and Decider recover from a snapshot and replay; inference outputs
  are logged, so Driver replay is deterministic. Only one Driver may be active, enforced by a policy
  entry in the log that fences others. Two Deciders may run at once because decisions are deterministic
  and the Executor ignores duplicate commits.
- The Executor is explicitly **not** a replicated state machine. Recovery should "aim for at-most-once
  execution"; on reboot it appends a special result entry and the agent reasons about what happened
  ("semantic recovery"). Actions must be idempotent or transactional, or the old Executor fenced. The
  paper does not claim exactly-once.
- Policy changes are log entries, applied without downtime.
- Backends: in-memory, SQLite, DynamoDB and an anonymized store. Overhead in their small task: about
  80 KB of log in 30 s, 70 KB of it the system prompt.
- Stated limits: one agent is assumed to act on the environment; multi-agent coordination is future
  work; external actors can change the environment under the voters.

**URL and licence.** https://arxiv.org/html/2604.07988 (abstract page
https://arxiv.org/abs/2604.07988: submitted 2026-04-09). No code link or code licence on either page.

**How it could apply.**

- **CONFIRMED:** the strongest published statement I found of what an agent layer wants from a
  substrate: a *linearizable, durable, typed append-only log per agent identity*, with single-writer
  fencing expressed as a log entry, snapshot-plus-replay recovery, and the commit decision recorded as
  its own entry before the effect. None of that is agent logic.
- **HYPOTHESIS:** this maps closely onto things SNC already has for one object: a stable identity,
  one owner, a totally ordered durable mutation history, term fencing. What SNC lacks for this use is
  (i) reading the history back after a checkpoint reclaims it, and (ii) the executor. So an outside
  agent layer in LogAct's shape would need *retained, readable history per object*, which DE-1 already
  lists as NOT proposed because it touches CC-2/CC-5. LogAct is evidence that this is the demand, not
  that SNC should meet it.
- **HYPOTHESIS (bears on DE-1's M10 mutant and the reviewers' crash-atomicity point):** LogAct avoids
  the "decision record and state change in two commits" problem by making the decision *be* a log
  entry and deriving state by playing the log. In SNC terms: the Decision object's mutation is the
  authoritative record, and anything else is derived from it. That is a design stance to test, not a
  result.
- **CONFIRMED:** Meta's own design does not get exactly-once effects from a linearizable log. It falls
  back to at-most-once plus reconciliation by the model. This agrees with SNC's existing "no end-to-end
  exactly-once claim".

**Read level.** READ (HTML full text as relayed).

---

## Lead 4. "Idempotency Is Not Recovery": a fault-injection study with crash points SNC can reuse

**SNC problem.** Crash-atomic decision records; counting what a durable record actually buys; the
DE-1 case list and mutants; fair measurement.

**What the source says.**

- Single-author preprint (Song Xu, UESTC), arXiv 2611.23353v1, 17 Nov 2026, not peer reviewed. One
  same-team runtime with ablations, not external frameworks. Target is a controlled SQLite service
  whose oracle is kept separate from the runtime's ledger.
- Ten fault points: F1 invalid/stale authority; F2 crash after reservation; F3 crash in flight before
  effect; F4 effect then response loss; **F5 effect before ledger completion, then crash**; F6 evidence
  write or sync error; F7 ledger completion failure; F8 pause/resume/hard stop; F9 replay or duplicate
  delivery; F10 evidence tampering.
- Outcome vocabulary: unauthorized, duplicate, lost, orphaned, ambiguous, unresolved, recovery success,
  correct effect once, evidence missing/corrupt, false block.
- Results per platform (7,513 trials each on Windows and Linux): full runtime 0/200 repeated effects
  against 117/200 for each baseline; without the ledger 170/170 orphaned effects; **without
  reconciliation, 100/100 outcomes stayed ambiguous and orphaned even though there were no
  duplicates**. "Duplicate suppression did not make outcomes knowable."
- Cost: a median of 4 extra SQLite transactions and about 10,204 bytes per action; throughput of the
  full configuration about one-seventh of the fail-open baseline (Linux 41.94 against 318.81 ops/s).
- An honest weak spot it reports about itself: under evidence-write faults (F6) the full runtime left
  75/100 trials with missing evidence and unresolved state.
- Limits it states: same-team ablations, single host, process kills only (no power loss), 24 cases
  reused heavily, one supplement designed after outcomes were known. No public code or data.

**URL and licence.** https://arxiv.org/html/2611.23353v1 · paper CC BY-NC 4.0 per the author
footnote; no repository.

**How it could apply.**

- **CONFIRMED:** an independent source separates the same four things SNC's CORE_APPLICATION_MODEL
  separates (intent, attempt, receipt, reconciliation) and *measures* that removing reconciliation
  leaves outcomes unknown even with perfect deduplication. That supports DE-1's C4 ("outcome UNKNOWN,
  no resend") as a required outcome and not a failure.
- **HYPOTHESIS:** its F1 to F10 list is a ready-made checklist against DE-1's crash points. DE-1 has
  F2, F3, F4, F5, F8 and F9 in some form. It has **no case for F6/F7: the evidence write itself fails
  or the ledger completion fails after the effect**. That is exactly the reviewers' crash-atomicity
  concern, and this paper shows it is where even its own best configuration did worst.
- **HYPOTHESIS:** a state-native owner could shrink the paper's "4 extra transactions per action",
  because reservation, in-flight mark and completion would be mutations of one object in one shard's
  WAL. That would be a *measurable* claim (transactions or WAL groups per action, bytes per action),
  in the units this paper already reports. It is a guess until measured, and AR-1 ended NARROW on a
  neighbouring question.
- **Caution (CONFIRMED by the paper):** this is one implementation tested by its author. Treat the
  numbers as an existence result, not a benchmark.

**Read level.** READ (v1 HTML as relayed).

---

## Lead 5. ACRFence: restore is a security boundary; idempotency keys break after a rewind

**SNC problem.** "Branch from here" and recovery in CORE_APPLICATION_MODEL; identity of an action
across replay; approvals that must not be reusable after a rollback (DE-1 C6, C13).

**What the source says.**

- Checkpoint-restore rolls back the agent's state but not the outside world. After a restore, a model
  may regenerate the *same intent* with a new UUID, timestamp or nonce, so the receiving service sees
  a new valid request. "The problem is that the precondition for idempotency is broken."
- Two attack classes: **Action Replay** (an irreversible action is reissued with a fresh ID after a
  rewind) and **Authority Resurrection** (a consumed one-time approval is reused after a rewind,
  possibly against a different target).
- Their small experiment (Claude Code CLI on Qwen3-32B, simulated MCP bank): 10 of 10
  checkpoint-restore trials produced a duplicate commit; a stateless approval check (signature and
  expiry only) let 2 of 2 reuse attempts through; a stateful check rejected all.
- Proposed mitigation: a proxy at the tool boundary logs every irreversible call with thread and
  branch IDs, arguments, result and consumed credentials; after a restore each new call is classified
  as *replay* (return the recorded result) or *fork* (intent changed: block, require an explicit
  fork). The post says this is a design still needing full implementation and evaluation.
- The post also lists public issue reports of re-executed tools after resume across several
  frameworks; the authors did not test those.

**URLs and licence.**
https://dev.to/yunwei37/acrfence-preventing-semantic-rollback-attacks-in-agent-checkpoint-restore-5eja
(an author's post) · https://arxiv.org/abs/2603.20625 (abstract only; submitted 2026-03-21). No code
repository or licence given.

**How it could apply.**

- **CONFIRMED:** the action identity must be *issued and stored by the durable layer before the
  action*, not generated by whatever re-runs. A regenerated request is not a retry.
- **HYPOTHESIS:** this is a point where a permanent-ObjectID substrate has something concrete to
  offer an outside agent layer: the purchase/intent object's ID is the idempotency key, it exists
  before dispatch, and it survives any rewind of the agent's own context because it is not part of
  that context. DE-1's design already does this ("persist one purchase identity"); ACRFence is the
  external argument for why.
- **HYPOTHESIS (new test, not in DE-1):** "Authority Resurrection" suggests a mutant DE-1 lacks:
  *restore the agent-side state to before an approval was consumed and check the approval cannot be
  spent again*. In SNC terms the consumed mark must live in the durable object, monotonic, and a
  branch or replay must never be able to un-consume it. DE-1's C13 (counterfactual branch) checks
  "zero effects" but not "consumed authority stays consumed".
- **CONFIRMED:** a substrate that offers cheap snapshot/fork (leads 9 and 13) makes this problem
  *worse* unless effects and consumed authority are kept outside the thing being rewound.

**Read level.** READ for the author's post; PARTIAL for the paper (abstract page only).

---

## Lead 6. Atomix: commit an agent "transaction" only when per-resource frontiers pass it

**SNC problem.** Ordering and isolation of effects across several resources without a global lock
(SNC: cross-shard follow-ups, no cross-shard conditional op, the C7 policy check DE-1 expects SNC to
lose); effect classes.

**What the source says.**

- Each tool call is tagged with an epoch from a monotonic allocator. A transaction records read scopes
  and effect scopes, then is sealed (a late addition aborts it). Each resource has a **frontier**
  that the orchestrator advances only after certifying that no earlier-epoch work on that resource can
  still arrive. A sealed transaction commits only when every touched resource's frontier has reached
  its epoch.
- Three effect classes: **bufferable** (staged, applied at commit), **reversible** (executed eagerly,
  compensated on abort, so outsiders "see them before commit"), **irreversible-gated** (held at the
  adapter and fired only at commit).
- Results on its own benchmarks: irreversible sends leaked 0/500 against 400/500 for a saga baseline
  and 200/500 for checkpoint-replay; 0 invariant violations under forced contention.
- What it does not claim: "We do not claim semantic validation, distributed deployment, or full
  crash-safe exactly-once." v1's limitations say deduplication was in-memory and "crashes before log
  persistence can allow duplicate effects"; v2 says the prototype "implements crash-safe deduplication
  but validates it only with unit tests." Several gated irreversibles can still partially commit:
  "atomic externalization across heterogeneous endpoints is impossible above the tool layer." "Hot
  resources serialize by design", and a hung agent can stall a frontier.
- About 2,000 lines of single-process Python; README calls it "an alpha research implementation".

**URLs and licence.** https://arxiv.org/html/2602.14849v2 · https://arxiv.org/html/2602.14849v1 ·
https://github.com/mpi-dsg/atomix (Apache-2.0 per README; 7 stars and 1 commit shown in a stored copy
dated 2026-10-25). Paper CC BY 4.0.

**How it could apply.**

- **CONFIRMED:** frontiers come from stream processing (the paper's own framing): progress per
  resource, not a global order.
- **HYPOTHESIS:** SNC's shards already produce a per-owner total order. A per-shard durable frontier
  ("nothing below sequence X on this owner can still change") is a quantity SNC's WAL could report
  cheaply, and it is the piece an outside layer would need to do Atomix-style commit across objects on
  different shards without a cross-shard conditional op. This is the only lead that speaks to DE-1's
  C7 (policy object on another shard). It is a research direction; it would touch the read contract,
  which DE-1 marks NOT proposed.
- **HYPOTHESIS:** the three effect classes are a more useful vocabulary than "idempotent or not" for
  a future effect executor: SNC's durable follow-ups are already "bufferable" (applied after commit).
- **UNRESOLVED:** what Atomix does when the orchestrator dies between firing a gated effect and
  recording it. The paper has an appendix on crash windows (the tool mentioned a "D.3") that I could
  not reach in either version.

**Read level.** PARTIAL (main text and limitations read; appendix D not reached). README READ.

---

## Lead 7. Cordon: shadow state plus an effect outbox, with a per-state crash table

**SNC problem.** Crash-atomic decision record; recovery rules by transaction state; outbox.

**What the source says.** (arXiv 2606.17573v1, 16 June 2026, Tsinghua and others; listed for EuroSys
2027.) It interposes at tool dispatch. Local writes go to shadow state. External actions go to an
**effect outbox** whose entries hold sink, payload handle, lineage handle, authority state,
idempotency key and release status. Commit writes a manifest, validates, promotes shadow writes and
releases approved outbox entries. Crash rules by state: prepared with no durable receipts aborts;
**executing with partial receipts requires manual review**; precommit is reconciled from the manifest;
"Dispatched effects are not resent without idempotency evidence." Metadata lives in ZODB FileStorage.
"The model gives ACID-like rollback semantics only for recoverable local state" and "the runtime
cannot physically undo the external world after release." Distributed use "would require a storage
backend designed for remote coordination."

**URL and licence.** https://arxiv.org/html/2606.17573v1 · no code link or code licence on the page.

**How it could apply.**

- **CONFIRMED:** a 2026 systems paper lands on the same answer as SNC's model for the ambiguous case:
  do not resend, escalate to a person.
- **HYPOTHESIS:** its crash table (one recovery rule per transaction state) is a good template for
  how DE-1's "recovery branches the application owns" could be counted fairly: count the states and
  the rule per state, in both arms, instead of counting lines. This bears directly on the reviewers'
  "how to count lines fairly" objection.
- **Evidence for the outside layer (CONFIRMED):** the authors name the storage backend as the thing
  that blocks distribution.

**Read level.** PARTIAL (first 100,000 characters; evaluation tail and limitations section not read).

---

## Lead 8. LangGraph (new, specific failure mode): two writers fork the checkpoint chain silently

**SNC problem.** Stale-worker fencing (DE-1 C8, mutant M3); what a conformance suite must test.

**What the source says.** A user report on the LangChain forum (first post 2026-09-01, last activity
2026-11-15): two processes, one `thread_id`, real Postgres, `durability="sync"`. Worker A is paused
with `SIGSTOP` during a model call; B takes over and finishes; A resumes. Both call `put_writes` with
the same task ID; `ON CONFLICT DO NOTHING` drops A's write but A is told it succeeded; A then writes a
new checkpoint under the same parent, the chain forks, A's branch becomes the tip, and B's final
checkpoint is unreachable. "both processes exit 0". The official conformance suite (89 clauses) uses
one saver writing in sequence: "There is no isolation clause anywhere" and "A saver cannot refuse a
write today." A deliberately unfenced saver still scores `conformance_level = FULL`. Issues #8796 and
#8894 were, per the reporter, closed in triage with a pointer back to the thread; no maintainer reply
appears. Limits stated by the reporter: one machine, two processes, no real partition.

**URL.** https://forum.langchain.com/t/a-checkpointer-that-accepts-two-concurrent-writers-still-scores-conformance-level-full/4460
(forum post; the reporter's repo github.com/bharatnpti/langgraph-write-ownership was not opened, so
its licence is unknown). The GitHub issues themselves were **not** read.

**How it could apply.**

- **CONFIRMED (as a user report, not a maintainer statement):** the widely used agent checkpointer
  interface has no way to refuse a superseded writer, and its test suite cannot detect that.
- **HYPOTHESIS:** this is the exact experiment DE-1 C8 describes (`SIGSTOP`, lease expiry, second
  worker). It gives DE-1 a sharper oracle: not only "worker 1's completion refused" but "worker 1 is
  *told* it was refused, and the history has one tip". "Silent drop that reports success" should be a
  named mutant.
- **HYPOTHESIS:** SNC's `expected_version` refusal with `E_VERSION_CONFLICT` and term fencing is the
  property this interface lacks. That is a real, already-built difference, and one an outside agent
  layer would feel. It is also a property SQLite with a version column has, so it does not separate
  the DE-1 arms.
- **Lesson for SNC's own tests (HYPOTHESIS):** a suite that only ever uses one writer cannot grade
  fencing. Worth checking that each SNC fencing contract has a test with a genuinely paused stale
  writer, not only a sequential one. I did not audit SNC's tests for this.

**Read level.** READ (forum thread).

Related, same forum: a community benchmark thread ("commit-time action validity", 2026-07-17) where
the advice given was that whether an effect committed "must come from the tool/environment boundary",
that the version guard "must be enforced atomically by the facade write", and that `thread_id +
node_name` "is not unique per operation" under loops. URL:
https://forum.langchain.com/t/feedback-requested-evaluating-commit-time-action-validity-in-langgraph-workflows/4178
(READ; the repo github.com/Harimay23/cav-bench was not opened). The adviser is a forum user, not
identified as a maintainer.

Also related: Restate's vendor post of 2026-06-15 lists the general failure modes of checkpoint-style
frameworks (re-running all calls after a mid-step crash, zombie writers, version drift). It is a
competitor's marketing post, so treat as claims.
https://restate.dev/blog/why-checkpointing-is-not-production-grade-durable-execution (READ).

---

## Lead 9. AgentFS (Turso): "one SQLite file is the agent", and an audit log written only on completion

**SNC problem.** Decision record relative to the effect; the unit of state an agent layer wants.

**What the source says.** The "entire agent runtime" (files, key-value state, tool-call history) "is
stored in a single SQLite file"; snapshot is a file copy. The spec (v0.4) defines a `tool_calls` table
with `started_at`, `completed_at`, `result`, `error`, and the rule: "Insert once when the tool call
completes." and "Records MUST NOT be updated or deleted (insert-only audit log)"; `completed_at` "MUST
always be set". The table has no status column. The auditing guide's sample timeline nevertheless
shows a `pending` row. README: "This software is in BETA."

**URLs and licence.** https://github.com/tursodatabase/agentfs (MIT; 3.5k stars in a stored copy dated
2026-10-31) · https://github.com/tursodatabase/agentfs/blob/main/SPEC.md (stored copy 2026-09-29) ·
https://docs.turso.tech/agentfs/guides/auditing.md

**How it could apply.**

- **CONFIRMED (from the spec as read):** an insert-on-completion, never-updated audit row cannot
  represent a call that started and did not finish. A crash mid-call leaves *no* record. This is the
  simplest possible example of the orphaned-effect window in lead 4.
- **UNRESOLVED:** the spec and the docs disagree about a `pending` state. The spec copy I read is
  older than the docs page may be; the implementation may have moved on. I did not read the code.
- **HYPOTHESIS:** useful as a *negative* reference when someone asks "why not just an audit table":
  intent must be written before the effect and completed afterwards, which needs either an update or
  two linked immutable records.
- **Evidence for the outside layer (CONFIRMED):** a popular project chose "one self-contained,
  copyable store per agent identity" as the unit. That is the per-object locality SNC is built around,
  delivered with a file.

**Read level.** READ (README, spec section, one docs page). Source code not read.

---

## Lead 10. Rivet Actors and Workflows

**SNC problem.** Per-identity state with co-located storage; what is lost on a crash; versioning a
replayed history.

**What the source says.** Architecture page: actors combine "compute and storage for in-memory reads
and writes"; self-hosted Rivet "can be configured to persist to postgres or rocksdb"; a custom store,
Epoxy, does per-key Paxos for key reservation (the README calls Epoxy a multi-region KV using EPaxos,
so the two pages differ); "there is no durable message queue/'mailbox' for actors"; a globally unique
key stays pinned to its region even after the actor is destroyed. Persistence page: `c.vars` "is never
saved", "Store anything that must survive in SQLite". README: each actor has its own SQLite database;
"All data lives in S3". Workflows page: "write steps idempotently" because "The next attempt observes
whatever the failed attempt already wrote"; state mutations made by a step that then throws "are never
rolled back"; `ctx.getVersion(name, latest)` pins a running instance to a version and "The resolved
version is recorded in history, so replays are deterministic."

**URLs and licence.** https://rivet.dev/docs/general/architecture/ ·
https://rivet.dev/docs/actors/persistence · https://rivet.dev/workflows/docs/failure-and-recovery ·
https://github.com/rivet-dev/rivet (Apache 2.0; 7.1k stars in a stored copy dated 2026-12-12).

**How it could apply.**

- **CONFIRMED:** the closest open-source relative to SNC's shape that is marketed at agents (actor per
  identity, storage beside compute). It gets durability from per-actor SQLite over object storage and
  leaves step effects at-least-once.
- **HYPOTHESIS:** "record the resolved code version in the object's history" is a small, concrete
  technique for SNC's upgrade story (the Boruna review's "preserve the decoder and policy version").
- **UNRESOLVED:** which storage engine backs the hosted service, and when in-memory actor state is
  flushed. The pages I read do not say, and two pages describe Epoxy differently.

**Read level.** READ (three docs pages and the README).

---

## Short entries

**11. Flawless** (https://flawless.pages.dev/docs, READ; licence not stated on the page; beta 3 dated
Dec 2024 on the page). Wasm for determinism; a side effect "is executed only once and the result of
the operation persisted to a log file". For the ambiguous window it uses "a double commit system to
detect if we actually got a response"; an interrupted request returns `RequestInterrupted` unless the
call was marked `.idempotent()`. **CONFIRMED:** the same two-outcome rule as Golem (surface the
ambiguity, or opt in to retry), reached independently. **HYPOTHESIS:** "interrupted" as a first-class
result the application must handle is a cleaner contract than a hidden retry.

**12. Microsoft Agent Framework.** Checkpoints are taken "at the end of each superstep"; the page does
not say what happens to effects in a superstep whose checkpoint was not saved. The durable-agents page
is unusually direct: "Checkpointing doesn't make external tool side effects transactional or
exactly-once... A failure after an external write but before a durable commit can cause the operation
to run again." Each session is a durable entity capped at 1 MB of state. Checkpoint stores using
pickle are called out as a trust boundary. URLs:
https://learn.microsoft.com/en-us/agent-framework/workflows/checkpoints ·
https://learn.microsoft.com/en-us/azure/durable-task/sdks/durable-agents-microsoft-agent-framework
(READ; code licence not checked). **CONFIRMED:** a first-party vendor statement of the same limit.
**Evidence for the outside layer:** 1 MB per session entity is a real ceiling SNC objects would be
compared against.

**13. Fly.io Sprites.** "the durable state of a Sprite is simply a URL"; chunks in object storage,
metadata in SQLite made durable with Litestream; checkpoint and restore "merely shuffle metadata
around". The post gives no consistency model and no timings. URL:
https://fly.io/blog/design-and-implementation.md (READ). **CONFIRMED:** whole-machine checkpoints for
agents are cheap when chunks are immutable. **HYPOTHESIS:** this is the rewind capability lead 5 warns
about; it has no notion of effects that left the machine.

**14. Workflow engines marketed at agents** (all READ at one page each; licences not checked):

- **Hatchet** (https://docs.hatchet.run/llms/v1/durable-tasks.md): a durable task "must only either
  call methods on the durable context or spawn children"; side effects are pushed into child tasks.
  The page claims "exactly-once semantics" for the checkpoint log; it does not say what happens to a
  child killed mid-call. **HYPOTHESIS:** forcing all effects through a spawn boundary is the same
  shape as SNC's durable follow-ups.
- **Convex Workflow** (https://unpkg.com/@convex-dev/workflow@0.4.4/README.md): mutations have
  "exactly-once execution" because they are database transactions; actions have no retries by default
  and can opt for "at-most-once semantics"; journal limit 8 MiB; a changed workflow "will fail with a
  determinism violation". **CONFIRMED:** exactly-once is claimed only for steps that are transactions
  in the engine's own database, the same boundary DBOS draws.
- **Inngest** (https://www.inngest.com/docs/learn/how-functions-are-executed.md): steps memoized by
  hashed ID; the page does not cover a crash between running a step and saving its result.
- **Dapr Agents** (https://docs.dapr.io/developing-ai/dapr-agents/dapr-agents-core-concepts/):
  event-sourced workflow replay over a pluggable state store; the page gives no at-least-once or
  idempotency wording.
- **Trigger.dev** (https://indepth.dev/posts/1020/en/how-trigger-dev-checkpoints-containers, a
  third-party article, not Trigger.dev's docs): CRIU snapshots of the container at supported waits;
  "Preserving a socket's local state does not keep its remote peer alive." Not verified at the vendor.

**15. Agent "OS" and memory projects** (shallow):

- **AIOS** (https://arxiv.org/html/2403.16971v5, READ first 100k chars): context snapshots appear to be
  in-process; storage is "local files and vector database (e.g., chromadb)" with a version history and
  rollback; crash recovery and transactions are not addressed. **CONFIRMED:** the best-known "agent
  OS" paper is a scheduler and resource manager, not a durability design. Code licence not on the page.
- **Letta** (https://docs.letta.com/guides/core-concepts/stateful-agents/index.md, READ): state is
  "persisted in a database, so they are never lost"; the page says nothing about when a step is
  persisted relative to a tool call or about a crash mid-step. Not examined further.
- **SagaLLM** (https://arxiv.org/html/2503.11951v1, READ): saga compensation and validation agents on
  a LangGraph integration; durability is a stated goal with no mechanism or crash test; no code link.
  Low value for SNC.
- **"Always-On Agents" survey** (https://arxiv.org/html/2606.30306v1, PARTIAL): proposes five
  invariants for persistent agent state (authority monotonicity, scope non-expansion, deletion
  propagation, provenance preservation, rollback traceability) and reports that in its corpus "none
  ... reports recovery success or cost after corruption." **Evidence for the outside layer.**
  "Deletion propagation" is a requirement SNC's research notes mention (retention, redaction) but DE-1
  only tests as "unavailable".

**16. Small "replayable agent runtime" repositories.** A GitHub search surfaced at least five
single-author repos with near-identical designs (event-sourced SQLite, deterministic replay, fencing
tokens, approvals bound to an argument hash). I read one:
https://github.com/rouviere-german/replayable-agent-runtime (MIT, 0 stars, Python). It writes a
"scheduled" event and an outbox row keyed `run_id:seq` before a call and a "completed" event after;
a crash between repeats that one call; it uses `synchronous=NORMAL`, which it says does not protect
against power loss; replay restarts from the beginning each time. The others
(sariyarizwan/replayagent, jyothir-369/replay, ZiadiSafouene/Durable_Agent_Runtime,
RaphaelNY/durable-agent-runtime, smartcomputer-ai/lightspeed) are **SNIPPET-ONLY**.
**CONFIRMED (weakly, as an observation):** the owner's impression is right that many people are
building this. The ones found converge on the same single-node SQLite design, which is Arm A of DE-1.
None found builds on a state-native or per-core substrate.

---

## Cross-cutting findings

1. **Nobody claims exactly-once external effects.** (CONFIRMED across leads 2, 3, 4, 6, 7, 11, 12.)
   Every source that is careful about it ends at one of two outcomes for the "sent, result not
   recorded" window: retry if declared idempotent, otherwise stop and surface it. Golem's
   "exactly-once" and Hatchet's are scoped to their own log. SNC's existing stance matches the field.
2. **The record order that keeps coming up is four records, not two:** intent (with identity) durable
   before send; a hold on release until that is durable (lead 1); result; and a separate reconciliation
   outcome that may be "unknown" (leads 4, 7). AgentFS (one record, after) is the counter-example.
3. **Identity must be issued by the durable layer before the action** (lead 5), and consumed authority
   must not be rewindable. This is the most SNC-shaped requirement found: permanent IDs and monotonic
   versions are what it needs. It is also achievable with a table and a sequence.
4. **Fencing must be loud.** A silent drop that reports success forks history (lead 8).
5. **What an outside agent layer asks of a substrate** (leads 3, 5, 9, 15 survey), in the sources'
   own terms: a durable, linearizable, typed, *readable* history per identity; single-writer fencing;
   snapshot plus replay; cheap fork that does not un-consume authority; retention and deletion that
   propagate. SNC today supplies the first half of the first item (durable, ordered, single-owner) and
   fencing. It does not supply readable history after reclamation, snapshots across objects, or forks.
   Those are the same gaps DE-1 section 2 already lists as NOT proposed.
6. **I found no project that is state-native in SNC's sense** (objects executed in place on per-core
   shards with a built-in WAL) aimed at agents. The nearest are Durable Objects and Rivet (object +
   co-located SQLite) and Golem (worker + oplog). This is absence of a finding in a few hours of
   search, **not** evidence that none exists.
7. **No lead here solves a current SNC engineering problem outright.** The ones closest to current
   work are lead 1 (hold outbound effects on the same point that holds acknowledgements), lead 8 (a
   paused-stale-writer test and a "loud refusal" check), and lead 4's F6/F7 (failure of the evidence
   write itself). The rest inform a later effect executor or the parked DE-1.

## Suggested additions to DE-1 if it is ever un-parked (all HYPOTHESIS; DE-1 is parked by the owner)

- A case for "the evidence/ledger write itself fails after the effect" (lead 4, F6/F7).
- A mutant "stale writer's write is dropped but reported as success" and an oracle "history has one
  tip" (lead 8).
- A case "rewind agent-side state past a consumed approval; the approval must stay consumed" (lead 5).
- Count recovery complexity as states and one rule per state in both arms (lead 7), alongside lines.
- Report WAL groups or transactions per action and bytes per action in the same units as lead 4.

## Could not reach / only partly read

- **GitHub API** (`gh api`): refused for outside repositories in this session. All GitHub reading was
  through page fetches; no source tree was browsed. Commit dates did not render on any repo page.
- **Golem**: the GitHub repo page returned no licence, stars or dates; licence taken from a 2024 index
  page. The persistence/storage-backends page came back as a table of contents only. The two docs
  pages disagree on default idempotence behaviour (unresolved). Transactions/compensation pages not
  read.
- **Atomix**: the appendix on crash windows was not reached in v1 or v2 (page text beyond the tool's
  window). Repo read at README level only.
- **Cordon**: last ~20,000 characters (evaluation tail, limitations, related work) not read. No code
  found.
- **ACRFence**: paper body not read; findings come from an author's blog post plus the abstract page.
- **LogAct**: no code or licence found; date taken from the abstract page.
- **AIOS, "Always-On Agents" survey**: only the first 100,000 characters of each read.
- **LangGraph issues #8796, #8894, #7207, #6985**: not opened; described only through the forum
  thread. The two linked community repos were not opened.
- **AgentFS**: spec copy dated 2026-09-29 and docs disagree on a `pending` state; code not read.
- **Rivet**: hosted storage engine and state-flush timing not found; pages differ on Epoxy.
- **Trigger.dev**: read only via a third-party article.
- **Inngest, Dapr Agents, Letta, Hatchet, Convex**: one page each; crash-window behaviour not stated
  on those pages. Licences not checked.
- **Not examined at all** from the candidate list: Akka's agentic platform, Orleans-based agent work,
  Pydantic AI durable integrations, Agno, Mastra, kagent, E2B, Daytona, Zep/Graphiti, mem0, DBOS's
  agent material, Temporal's agent material. GitLab, Codeberg and sourcehut were not searched
  separately; one Codeberg hit in a search result was an unrelated fork and was not opened.
- Several pages were served from stored copies up to about ten weeks old (dates noted in the leads);
  star counts and statuses may have changed.
