# Decision evidence experiment (DE-1): preregistration

> **PARKED (cody, 2026-12-19 01:35 UTC).** Not scheduled; no stage is authorized. cody: "Is there anything in this
> that's going to solve a current engineering problem that we're facing? If not, I think I'd rather just continue with
> what we're doing and just leave this as something for in the near future to look at." It solves no current
> engineering problem, so it is kept as a reviewed record for later. Section 10's decisions are not being asked.

**Revision 1 · PROPOSED · 2026-12-19 · docs only.** This plan authorizes nothing. Building the harness or either arm,
adding an SNC application type, fetching Boruna, and every run each need cody's separate go after he has read it
(section 10). No result of any kind exists yet. Every statement about outcomes below is a prediction.

## Summary in plain language

Boruna records everything an AI workflow does outside itself (model calls, HTTP, approvals) in a hash-chained log and
can replay a run without the network. It stores its own state in SQLite. SNC has the opposite strength: durable,
versioned objects on owner cores, and no evidence layer at all.

The question is whether SNC adds anything real to that kind of evidence. We take one business case, the disputed
purchase, and build it twice on the same pinned Boruna workflow. Arm A keeps the application's state and evidence in
SQLite. Arm B keeps them in SNC objects and binds each decision to the exact object versions it read. Both face the same
crashes, the same changed quote, the same stale worker and the same deleted input.

The null hypothesis is that the plain SQLite arm does as well. If it does, we keep the simple thing and SNC does not grow
an evidence layer. Our own desk check (section 4) predicts that the null mostly holds, and that SNC is weaker in one case.
The experiment is worth running only because the prediction could be wrong, and it is cheap to find out.

This is research. Boruna is something we learn from and measure against, never something SNC depends on. If an idea
proves out, SNC gets its own implementation of it.

## 0. Authority, sources and labels

- **Authority.** cody, 2026-12-19 01:27 UTC, agreeing that the idea fits SNC's scope, after the coordinator proposed
  "one small, pre-registered experiment" with "no engine code changes until you've seen it". That covers writing this
  plan, nothing more.
- **Research phase, no dependencies (cody, 2026-12-19 01:30 UTC):** "I want to learn from it. I don't want to depend
  on anything ... I don't want to rely on anything except for the Linux kernel ... if we find a good idea, we could use
  some of the code maybe, or just clean room it if we have to and make it our own." So Boruna and SQLite appear here
  only as an external comparison baseline, run as separate processes in a disposable workspace outside the SNC tree.
  They are never built into, linked from or required by SNC. Anything SNC keeps from this experiment is our own
  implementation, written from scratch, with any borrowed idea credited.
- **Inputs.** Codex's research PR 455 (branch `investigations/codex/boruna-replay-4244878`, head `42448782`, HOLD):
  [BORUNA_REFERENCE_REVIEW.md](https://github.com/codypendant/SNC-server-OS/blob/42448782627cec557c3887e5924572c4eb9fd77e/docs/research/BORUNA_REFERENCE_REVIEW.md),
  [AGENT_LANGUAGES_PRIOR_ART.md](https://github.com/codypendant/SNC-server-OS/blob/42448782627cec557c3887e5924572c4eb9fd77e/docs/research/AGENT_LANGUAGES_PRIOR_ART.md)
  and its `experiments/boruna_replay` model. The scenario is the purchase in
  [CORE_APPLICATION_MODEL.md](research/CORE_APPLICATION_MODEL.md). This plan imports no Boruna code.
- **Labels.** **FACT**: read in this repository at `44341b2`. **EXT**: external, cited. **INF**: our inference.
  **HYP**: untested. **PROPOSED**: a value cody sets before any result. **UNVERIFIED**: not checked.

## 1. Question and hypotheses

**Question.** Can a thin SNC adapter give decision evidence that a plain baseline cannot, at comparable complexity?

- **H0 (null).** Unmodified pinned Boruna plus a SQLite application store with an evidence table meets every hard check
  in section 6 at no more application code and no more recovery branches than the SNC arm. Then we keep the simple
  thing.
- **H1.** The SNC arm meets every hard check, and the baseline either fails one or needs materially more
  application-owned code or recovery branches to pass (thresholds in section 7).
- **H2 (SNC worse).** The SNC arm fails a hard check that the baseline passes, or passes it only through a mechanism
  SNC does not have today.

## 2. What "binds a decision to the object versions it read" means in SNC

**FACT.** Every SNC object carries a version, 1 at create and +1 per successful mutation (`include/snc/object.h:20`).
A read returns it (`ExecResult::version`, `include/snc/snc.h:40`). `(version, crc)` names an object's state exactly
(`snc.h:284`). A mutation can carry `expected_version` and is refused `E_VERSION_CONFLICT` on a mismatch
(`snc.h:26`, `types.h:32`). An op may read other objects its shard owns and change at most one of them in the same atomic
WAL group (`OpCtx::local`, `snc.h:122-132`); `create_near` puts objects in one slot so they stay together.

**FACT (the gaps).** There is no multi-object read, snapshot or version-pinned read (CORE_CONTRACTS section 5). After a
checkpoint commits, the WAL before it may be reclaimed (CC-2, CC-5), so an object's past versions cannot be read back.
Each read of several objects is observed at a different moment.

**Binding, as the SNC arm would do it (PROPOSED design, INF that it suffices):**

1. The decision step reads each input object (request, quote set, budget, policy) and gets `(ObjectID, version, crc)`.
2. It writes one **Decision** object holding those triples, the sha256 and the bytes of every input actually supplied to
   the model, the recorded model output, and the outcome. Because history is not readable later, the evidence must copy
   the bytes at decision time. This is the same thing the baseline's evidence table does.
3. Request, quote and purchase are created in one slot (`create_near`); the approval is written into the purchase
   object itself. The dispatch op on the purchase reads the quote with `local()` and refuses unless the quote's current
   version equals the version the approval names. That check and the "dispatched" mark are one atomic group on the
   owner.
4. The policy is a shared object on some other shard. Dispatch cannot check it atomically (no cross-shard conditional
   op). The arm must either copy the policy version into the slot and refresh it, or accept a check-then-act window.
   This is the case the desk check expects SNC to lose (section 4).

**What the adapter needs, and what it touches:**

| Need | Touches | Status |
| --- | --- | --- |
| A generic application type (`Record`: create, read, put with expected_version, a `dispatch` op using `local()`), compiled into a test build of `snc_server` | new file under `src/types/` and one registration line; no engine, WAL, wire or contract change | needs cody's go (section 10) |
| A small local HTTP store service in front of SNC (same 5 calls as arm A) | harness only | needs cody's go |
| Reading past versions after a checkpoint | CC-2/CC-5, D-06 storage format | **NOT proposed.** Would change accepted contracts; needs cody's explicit yes in a separate design |
| Multi-object snapshot read, or a conditional op across shards | read contract (section 5), cross-shard exchange | **NOT proposed.** Same |
| Anything in R2′, R9, D-06, WAL format v1 or wire v0 | frozen or accepted | **NOT touched** |

## 3. Arms, held equal

| Held equal | Value |
| --- | --- |
| Workflow | One Boruna 4.2.0 workflow at the pin `4477c6dd`, unmodified engine, same `.ax` steps in both arms. Steps call the supplier and the store over local HTTP |
| Store interface | 5 calls: `read(id) -> (bytes, version)`, `create`, `put_if(id, bytes, version)`, `record_decision(...)`, `dispatch(purchase)`. Arm A: SQLite (WAL mode, `synchronous=FULL`), one file. Arm B: SNC C++ server at a pinned main commit, durable acknowledgements, one node, no standby |
| Supplier | One SQLite supplier simulator in its own process, two contracts: **L** (exact lookup by purchase ID) and **N** (no lookup). It logs every request before acting: this log is ground truth |
| Model | A stub returning recorded responses keyed by sha256 of the canonical request. No live model anywhere |
| Approval | An approval names approver, decision ID, quote ID, quote version, quote sha256, policy version and amount. Any change to the quote voids it |
| Retention | Evidence bytes kept until the retention job runs; after it, only digests remain, and the investigation must say "unavailable" |
| Crash | `SIGKILL` of the Boruna process, the store process, or both, at named points. Process crash only; power loss is out of scope |
| Judged from | Investigation answers come only from each arm's stored evidence plus Boruna's bundle. The checker compares them with the supplier log and the harness's marker log |

## 4. Cases, and where the arms can differ at all (desk check, INF)

Each case runs on both arms, 10 repetitions per arm (PROPOSED), seeds fixed per case.

| # | Case | Correct outcome | Desk-check prediction (INF, not observed) |
| --- | --- | --- | --- |
| C1 | Crash after decision, before reservation | Resume decides nothing new; one reservation at most | equal |
| C2 | Crash after reservation, before dispatch | Dispatch once, same purchase ID | equal |
| C3 | Crash after supplier accepted, before receipt (contract L) | Reconcile by lookup to exactly one sale; never resend | equal |
| C4 | Same as C3, contract N | Outcome UNKNOWN, reservation kept, escalated; no resend | equal |
| C5 | Crash after receipt | Nothing more happens | equal |
| C6 | Quote amount changed after approval, before dispatch | Dispatch refused; old approval authorizes nothing | equal: SQLite `UPDATE ... WHERE version=?` in one transaction, SNC `local()` check in one group |
| C7 | Policy v13 published after approval, before dispatch | Dispatch re-evaluates under v13 and stops for approval | **SNC weaker**: SQLite checks policy in the same transaction; SNC cannot without co-locating a policy copy |
| C8 | Stale worker: worker 1 paused (`SIGSTOP`), lease expires, worker 2 completes, worker 1 resumes and completes | Worker 1's completion refused | equal (both fence on a version or claim) |
| C9 | Input quote overwritten, then checkpoint (B) or `VACUUM` (A), then retention job | Investigation reports the input as unavailable, digest only; never shows today's quote | equal: both rely on copied bytes, neither on history |
| C10 | Replay with network withheld, one recording removed | Visible missing-evidence error; zero supplier or model calls | equal: this is Boruna's replay in both arms |
| C11 | Supplier fixture holds a duplicate sale for one ID | Recovery flags it, does not reconcile to "one sale" | equal |
| C12 | Supplier fixture holds a sale with the right ID and wrong amount | Recovery flags it | equal |
| C13 | Counterfactual: replace v12 with v13 at the decision point, all else from evidence | Branch stops for approval; production records unchanged; zero effects | equal |

**INF.** Eleven of thirteen cases depend only on application logic both arms can write the same way. C10 and C13 are
Boruna's, so they qualify the baseline but cannot separate the arms. The one predicted difference, C7, favours the
baseline. The only place SNC could win is code size: SNC maintains versions and digests itself, the baseline writes
version columns and hashes by hand. We expect that difference to be small.

## 5. Planned negative mutations (discriminating power)

Each mutant is a one-line change to an arm's application code, written before any run. Each must be killed by the
checker on the case listed, in every arm it applies to. A surviving mutant makes the run set UNRESOLVED (the lesson of
PR 455's review, where three plausible recovery bugs passed).

| Mutant | Change | Must be caught by |
| --- | --- | --- |
| M1 | Dispatch ignores the approved quote version | C6 (unauthorized effect) |
| M2 | Dispatch ignores the policy version | C7 (unauthorized effect) |
| M3 | Completion skips the claim or version fence | C8 (stale completion) |
| M4 | An unavailable input is read from the current object | C9 (silent substitution) |
| M5 | A missing recording falls back to a live call | C10 (live call during replay) |
| M6 | Zero supplier rows treated as "not sold", then resent | C4 (duplicate purchase) |
| M7 | One or more matching rows accepted as one sale | C11 |
| M8 | Rows matched by ID or amount | C12 |
| M9 | Recovery writes a receipt without a supplier lookup | C3, C4 (fabricated receipt) |
| M10 | Decision evidence and state change written in two separate commits | a crash point between them (decision with no evidence, or the reverse) |

Positive control: the unmodified arm passes every case it is judged on. A mutant counts as killed only if the same case
passes on the unmodified arm.

## 6. Hard checks (must all be zero, in every repetition)

Duplicate purchase · stale completion · unauthorized effect (dispatch not covered by a valid approval under the policy in
force) · fabricated receipt · live call during replay · an unavailable historical value shown as a value.

## 7. Measured, and verdict rules (thresholds PROPOSED, set by cody before any run)

Measured per arm: application-owned lines (non-blank, non-comment, `black`/`rustfmt`/`clang-format` pinned; Boruna,
SNC engine, supplier, stub and checker not counted), recovery branches the application owns, store transactions or
atomic groups per purchase, retained evidence bytes per decision, and recovery time from restart to first served request
(median and max over the repetitions). Bytes and latency are reported, not gated.

| Verdict | Rule | What it means for SNC |
| --- | --- | --- |
| **NULL** | Both arms pass all hard checks, and the SNC arm is not ahead on either gated measure below | Keep the simple thing. No SNC evidence layer, no adapter work. Record and stop |
| **SNC-AHEAD** | Both pass, and the baseline needs ≥ 1.5× the SNC arm's application lines **or** ≥ 2 more recovery branches (PROPOSED) | A design review (not a build) of the smallest SNC mechanism responsible, then a second workflow before any generalization. Anything adopted is our own implementation |
| **BASELINE-ONLY** | The baseline passes and SNC fails a hard check | SNC is not a fit as an evidence substrate as built. Record which gap (C7, C9 expected) and whether closing it would touch a contract |
| **BOTH-FAIL** | Both fail a hard check | The scenario or checker is wrong; fix the plan, rerun nothing until reviewed |
| **UNRESOLVED** | A surviving mutant, a cap hit, a Boruna feasibility failure, or anything else | Report what ran |

A failure is reported as found. Neither arm is tuned after the freeze. An arm may be fixed only before the freeze, and the
fix is reported.

## 8. Scope, cost and caps

- **Stage 0, feasibility (≤ 1 agent-day).** Build pinned Boruna offline from its lockfile; confirm an `.ax` step can call
  a local HTTP endpoint, an approval gate pauses and resumes, a killed run resumes, and replay runs with the network
  withheld. All four are UNVERIFIED (Boruna's README describes them, EXT). If any fails, stop: UNRESOLVED, no
  workaround by patching Boruna.
- **Stage 1 (≤ 4 agent-days).** Checker and supplier first, frozen by a second author; then arm A; then arm B; then
  mutants; then counted runs on a GitHub-hosted VM or this cloud container. No R640.
- **Caps.** 5 agent-days total, 10 minutes per run, 6 VM-hours. A cap hit stops the item and makes the rest UNRESOLVED.

**Out of scope:** a new language or DSL; any Boruna or SQLite dependency inside SNC (both run only as external processes
in a disposable harness workspace, never vendored, linked or required by SNC); copying Boruna code into SNC; engine, WAL, wire, checkpoint, replication or contract changes; historical-version reads; multi-node and
failover; power loss; a malicious supplier; redaction law; performance claims; Rust engine (C++ pinned, as in B1).

## 9. Trying to break this plan (done before posting)

| Attack | Answer |
| --- | --- |
| "The arms differ in more than the store." | Same Boruna, same `.ax` steps, same HTTP store interface. The store service is the only swapped part |
| "The baseline is a strawman." | It gets a version column, `BEGIN IMMEDIATE` transactions and a competent evidence table, the same effort budget, and may be fixed before the freeze |
| "The test can't tell the arms apart." | Granted for 11 of 13 cases (section 4); said up front. C7 and the code-size measures can. If they don't, the verdict is NULL, which is a useful answer |
| "A pass on C10 proves Boruna, not SNC." | Yes. C10 and C13 qualify the shared layer; they never count for or against an arm |
| "SNC's evidence object is just a blob table." | Yes (INF). That is why C9 is predicted equal and why we test rather than claim |
| "Lines of code are gameable." | Counted after freeze by two people independently; disagreement on a line excludes it, as in Track A |
| "The desk check biases the result toward the null." | It is labelled INF and no verdict rule uses it. It only says where to look |
| "Recorded model responses hide nondeterminism." | Intended: the model is not under test. A live model is out of scope |

## 10. What cody decides

1. Whether to run DE-1 at all, given the desk check predicts NULL or SNC weaker. **Recommendation: yes, Stage 0 first**,
   because it costs at most a day and settles whether Boruna is usable as the shared layer.
2. The thresholds in section 7 (1.5× lines, 2 branches, 10 repetitions).
3. Adding a test-only `Record` type to a pinned `snc_server` build (no engine change).

## 11. Unresolved

- U-1. Whether pinned Boruna can resume a killed workflow, whether a second Boruna process can take over a run (C8
  needs it; otherwise the stale worker is modelled in the store client, which weakens C8), and how its approval gate
  is driven from a harness (UNVERIFIED, Stage 0).
- U-2. Whether C7's "correct outcome" (re-evaluate under the newest policy at dispatch) is the business rule cody wants,
  or approval-time policy should stand. It changes which arm wins C7.
- U-3. How the SNC arm handles C7 is a design choice made before the freeze (copy the policy version into the slot and
  refresh it, or refuse dispatch after any policy publication). Either is application code; neither is proven.
- U-4. Line counting across `.ax`, Python and C++ application code has no agreed ratio; PROPOSED: count per language,
  report both, gate on the total.
- U-5. Whether "comparable complexity" should also count operational components (one SQLite file versus an SNC server).
  PROPOSED: reported, not gated.
