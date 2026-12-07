# SNC direction assessment: engineering and product direction after Tracks A and B

**Status: PROPOSED. Codex approved it for documentation merge with targeted corrections, now applied
(`docs/handoff/PR246_Codex_Review.md`). Merging adopts nothing: it does not adopt the recommendation, cancel or defer
B1, suspend any authorization, or approve a product direction. Each of those is a separate owner decision (section 7).**

- **Asked for by:** Codex's review of PR #244 (`docs/handoff/TRACK_B_B2_Codex_PR244_Review.md`, section 6): "a separate
  engineering and product-direction assessment using the completed B2 evidence alongside the other previously approved
  comparisons."
- **Question:** cody's directive of 2026-11-22 (`docs/handoff/SNC_Next_Research_Direction_20261122.txt`): full
  state-native OS, focused agent runtime, SDK, or hybrid. This is the report `docs/DIRECTION_COMPARISON_PLAN.md`
  section 5 names, answering the directive's five criteria.
- **Boundaries:** docs only. No code, runs, R640 work, dependencies, or change to any frozen or accepted contract,
  criterion, ADR or recorded verdict. Recorded verdicts are quoted. Where this report applies a rule to them (section
  3), it says so, and that application is for Codex to confirm.
- **Labels** (`docs/ENGINEERING_PRINCIPLES.md`): **FACT** read in this repository; **EXT** external, cited; **INF**
  inference or derivation; **HYP** untested estimate; **UNRESOLVED** the evidence does not decide it; **PROPOSED** a
  number for cody to set.
- **Review:** an independent adversarial review (Opus) checked every number against its record and tried to break the
  reasoning. It found 8 major and 17 minor problems and 5 unresolved points in the first draft. All are applied or
  recorded here (section 9).

## 1. Recommendation

**Make no new implementation commitment to any direction until there is stronger technical and commercial evidence.
Keep SNC as preserved research, and make the next step a small, time-boxed demand investigation, not engineering:
find out whether the measured SNC capacity advantage, or the agent-execution and provenance capabilities, address a
valuable customer problem that existing infrastructure does not already solve. Reopen engineering only for a named
need, with its own plan and criteria.**

This is not a finding that the SNC architecture is uncompetitive, and nothing is abandoned. The evidence holds two
findings that point in different directions [FACT, sections 2-4]:
1. existing engines reproduce the tested agent guarantees with relatively small additions;
2. SNC showed a substantial single-node advantage in durable cross-entity settlement: 39,132 settled ops/s at a 10 ms
   p99, where Restate RS-02 failed at 2,500 and the PostgreSQL outbox OB-02 at 10,000, and it recovered 1M entities in
   1.745 s. The formal B2 verdict is UNRESOLVED only because no baseline recovery measurement exists.

Neither finding establishes a commercially viable product on its own. That is what the demand investigation tests.

The recommendation splits into three separate owner decisions, set out in section 7 and never bundled:
1. pause new implementation commitments pending demand validation;
2. defer or cancel B1;
3. authorize the demand investigation and its preregistered criteria.

Whatever cody decides on those, these stay as they are (Codex's review of #246, section 5):
- no Rust implementation; SNC-ADR-RUST-001 stays accepted, with the guarantees specification authoritative over both
  C++ and any future Rust implementation;
- SNC-ADR-PRODUCT-001 and OD-P2 (general-SNC falsification "suspended, not concluded",
  `docs/handoff/PR183_Owner_Decisions.md`) are not modified;
- no custom replication or raft-rs work;
- the C++ implementation, differential-testing evidence, guarantees, models, reviews and raw results are preserved;
- the R640 raw evidence is archived off-host **before any reinstall or retirement of the R640**
  (`TRACK_B_B2_Codex_PR244_Review.md` section 5).

**Why, in one paragraph.** Under the rules fixed before any result (plan section 6), Track A's formal outcome supports
neither product direction, and Track B has no conclusion [section 3]. The direction with the most supporting evidence
is an SDK: AR-1's NARROW was pre-registered as "evidence for an SDK, not a runtime", Codex called an SDK or light
state and provenance layer "a serious candidate", and Track A showed that idiomatically written arms on every engine
miss guarantees (71 to 86 of 114 runs pass) [FACT]. But Track A also showed that each engine reaches all five
guarantees once someone targets them, with 0 to 18 lines of new infrastructure and 212 to 310 host-language lines for
the whole arm, scenario included [FACT]. So an SDK's content is real but small, and whether anyone would adopt it
rather than write it is a demand question no engineering can answer. No recorded buyer evidence exists [FACT: product gate 7.2
step 3 never ran]. That is an evidence gap, not evidence that demand is absent. A demand check costs cody-hours; any build costs agent-weeks or more [HYP].

## 2. The evidence, verified against the records

### 2.1 Track A: agent runtime (campaign dc1-tracka)

Source: `bench/results/dc1-tracka/COUNTED_RESULT.md`, accepted by Codex (`docs/handoff/PR207_Codex_Review.md`).

| Item | Value [FACT] |
|---|---|
| Formal outcome | **Row 1:** "neither product direction, on this evidence", for the frozen SNC candidate. Known before the run (O-5 UNSUPPORTED; cody: "Keep rules.", 2026-11-28) |
| SNC arm | 79 of 94 runs pass; O-4.calls violated in 15 (the arm does not record the reply kind); O-1/O-2 causality subclauses and O-5 UNSUPPORTED |
| Competitors, step 1 (written as an application normally would) | DBOS 73/114, Restate 71/114, Temporal 86/114, LangGraph 86/114; mostly O-4.calls |
| Competitors, step 2 (smallest additions that make O-1 to O-5 pass) | each **114 of 114**, within the limits |
| Step-2 size (N = new infrastructure; total = whole arm, scenario included) | DBOS N 18, 212 Python + 21 JSON; Restate N 0, 280 Rust + 49 other; Temporal N 0, 310 Python + 41 other; LangGraph N 0, 256 Python + 20 JSON |
| Diagnostic only | Row 2's conditions are met for each of the four engines ("SDK at most, over that engine"). It does not override row 1 |
| Codex | "Do not authorize an SDK pivot, additional SNC runtime implementation, or changes to the original state-native substrate based on Track A alone." |
| Not measured | Performance and operations (W6), skipped by cody 2026-12-02 (`TRACK_A_W6_Owner_Decision.md`) |

### 2.2 AR-1 G3: SNC's focused runtime against plain DBOS

Source: `experiments/ar1/results/G3_REPORT.md`, `docs/handoff/AR1_G3_Outcome_Accepted.md`,
`docs/handoff/PR196_Codex_Final_Review.txt`.

| Item | Value [FACT] |
|---|---|
| Outcome | **NARROW**, accepted |
| Correctness | SNC 2,560/2,560; plain DBOS step 2 2,560/2,560 with **284 added lines** (L = 300); plain step 1 had 1,480 violations |
| Cost | SNC adds 4.74 ms per consequential commit at p50 and 11.14 ms at p99; task p50 597.2 ms vs 521.2 ms; runtime 913 vs 491 lines |
| Pre-registered reading | "NARROW: plain DBOS meets items 1-7 within that line count. That is evidence for an SDK, not a runtime." (`AGENT_RUNTIME_DECISION_PACKAGE.md` 7.1) |
| Codex consequences | Don't expand the custom S1 runtime to duplicate DBOS; "treat an SDK or a light state and provenance layer as a serious candidate"; keep the OS research; don't choose a direction from AR-1 alone |
| Kept findings | After a workflow step reorder, SNC's recovery failed (`NoResultFound`); plain DBOS step 2 completed. Plain step 2 was written knowing the checker's clauses. One VM |

### 2.3 Track B: the state-native substrate (campaign dc1-trackb)

Source: `bench/results/dc1-trackb/CRITERIA.md` (frozen 833ef22, amendment 1), the B2 result files, and
`docs/handoff/TRACK_B_B2_Codex_PR244_Review.md`.

**B1, durable object execution: NOT RUN** [FACT]. No B1 result, runner or PostgreSQL screen exists in the repository.
cody excluded Garnet from B1 on 2026-12-02 (`docs/handoff/TRACK_B_Garnet_B1_Owner_Decision.md`): that decision
changed B1's gating baseline to PostgreSQL 18 only (a PASS against PostgreSQL is capped at NARROW) and kept B1 in the
plan. The PostgreSQL B1 baseline was built and passed durability (#209). After that the work went to B2 (#213 onward),
and no record says B1 was dropped or deferred.

**B2, durable messaging between entities** (1M entities, all transfers cross-shard, SLO p99 full settlement ≤ 10 ms):

| System | Capacity at SLO | Recovery at 80% | Record [FACT] |
|---|---|---|---|
| SNC Profile A | **39,132 ops/s**, 3 of 3 confirmations (higher rates failed on overload rejections) | served 1.54 s, settled 1.745 s after restart; judge passed (1,000,000 accounts, 0 bad, 70 in doubt within bounds); one valid attempt, replacing two harness-invalid ones | `B2_SNC_RESULT.md`, `B2_SNC_RECOVER_RESULT.md` |
| Restate RS-02 | **below 2,500 ops/s**: 603 of 603 probes missed at the floor; ack p50 19.4 ms | not run, not comparable (I1) | `B2_RESTATE_RESULT.md` |
| PostgreSQL outbox OB-02 | **UNRESOLVED**: 5,000 passed a bisection step, 10,000 failed (valid run), 7,071 invalid twice (conservation check failed while credits were still queued; worker stall unexplained) | not run, not comparable (I1) | `B2_OUTBOX_RESULT.md`, `B2_OUTBOX_FORENSIC.md` |

**Gating baseline:** Restate RS-02. The plan's gating order is Restate, then the outbox, and the first
durability-qualified baseline gates; RS-02 qualified, so it is the formal B2 gating baseline and OB-02 is diagnostic
(Codex, review of #246, 2.A). The OB-02 comparison stays recorded as reviewed.

**Pair verdicts, as ruled by Codex (Interpretation B of I1): SNC vs RS-02 UNRESOLVED (the formal B2 pair); SNC vs
OB-02 UNRESOLVED (diagnostic).**
Capacity advantage established (at least 15.6x and at least 3.9x); recovery comparison unavailable. Neither pair is
PASS, FAIL or NARROW, here or anywhere.

### 2.4 Earlier evidence that frames Track B [FACT]

| Evidence | Value |
|---|---|
| Over TCP vs our own shared-memory server (`docs/ROUTING.md`) | owner-routed 1.30x in memory, **1.23x durable** |
| In process vs our own striped-lock map, all remote | durable **0.91x** (`docs/BENCHMARKS.md`); in memory with huge pages on both sides **0.87x** (`docs/HUGEPAGES.md`) |
| Plan's written prior (plan section 2) | "B1 most likely ends FAIL or NARROW at the proposed thresholds" |

## 3. What the frozen rules give (a derivation, for Codex to confirm)

Applying plan section 6 to the recorded verdicts, rows in order, first match wins [INF: this report's application]:

- **Track A:** row 1, "neither product direction, on this evidence", as Codex ruled. Row 2 is met diagnostically for
  all four engines.
- **Track B:** rows 1 to 5 need B2 to be PASS, NARROW or FAIL. B2 is UNRESOLVED and B1 was not run, so only the last
  row matches: "**No Track B conclusion.** What ran is reported as it is."
- **Hybrid:** plan section 6 needs both a Track A "runtime" or "SDK" row and a Track B continuation row. Neither exists.

So, on the pre-registered rules, **the campaign establishes no new implementation direction** (Codex: "correct"). Track
B's answer is absent, not negative, and the formal verdict must not hide what was measured: SNC settled 39,132 ops/s
within the 10 ms SLO, at least 15.6x the gating baseline Restate RS-02 (below 2,500) and at least 3.9x the diagnostic
PostgreSQL outbox OB-02 (below 10,000), and recovered correctly at 31,305 ops/s [FACT].
Track A's row 1 records that the frozen SNC candidate failed the guarantee set (O-4.calls in 15 of 94 runs; O-5
UNSUPPORTED); it is not a result about agent runtimes in general. The recommendation is what to do given that.

## 4. The five criteria of the directive

Summary matrix (detail below). Columns are the plan's four directions.

| Criterion | Full OS / substrate | Agent runtime | SDK | Hybrid |
|---|---|---|---|---|
| 1. Already solved elsewhere | single-object durable execution: yes, by production engines [INF; B1 not run]. Cross-entity messaging: yes in function, not at this SLO in this campaign | yes: four engines meet O-1 to O-5 | the guarantee layer: yes, once targeted (0-18 N lines) | both columns |
| 2. SNC demonstrably improves | B2 settled capacity, pair UNRESOLVED | nothing beyond plain DBOS (G3) | nothing measured beyond what step-2 arms do | nothing |
| 3. Not readily reproducible | none established | none (diagnostic) | none (diagnostic) | none |
| 4. Effort [HYP] | many agent-months | weeks to months | days to build, ongoing upkeep | sum of both |
| 5. Benefit justifies complexity | not on this evidence [INF] | no [INF] | unknown: depends on demand | no [INF] |

### 4.1 What existing systems already solve

- **The agent guarantees** [FACT, 2.1]. Recovery, memory with one writer, tool-effect safety, decision reconstruction
  and durable events (O-1 to O-5) are met by each of DBOS, Restate, Temporal and LangGraph at step 2. Decision
  reconstruction (O-4), the closest thing to SNC's provenance idea, is among them. They are **not** met by default:
  idiomatic step-1 arms failed 28 to 43 of 114 runs, mostly on O-4. Step 2 was written against a known checker.
- **SNC's own focused runtime** [FACT, 2.2]: plain DBOS plus 284 lines matched it, at lower latency.
- **Durable single-object execution** [INF]: production engines run logic next to the data with commit-wait
  durability (PostgreSQL; Garnet too, were its recovery defect fixed). B1 would have measured SNC's margin; it did not
  run, and the prior was a small margin (1.23x over sockets against our own baseline).
- **Durable cross-entity messaging**: functions the baselines have that SNC lacks, from their documentation [EXT, plan
  4.3]: Restate journals and retries arbitrary code, with timers and signals; PostgreSQL gives transactions, SQL and
  mature operations. In this campaign neither showed a capacity at a 10 ms settlement SLO [FACT]. Conservation held in
  every valid run. The outbox forensic found "no unexplained per-account monetary discrepancies" (Codex's wording), but
  its workers stalled with credits queued, and a credit not applied by its deadline is a settlement failure [FACT,
  `B2_OUTBOX_FORENSIC.md`].

### 4.2 What SNC demonstrably improves

- **One measured edge** [FACT]: on one node with 8 server cores, SNC settles cross-entity transfers within a 10 ms
  p99 at 39,132 ops/s, where RS-02 failed at 2,500 ops/s and OB-02 failed at 10,000. It recovered 1M entities,
  serving in 1.54 s and settling in 1.745 s.
- **Recovery path** [INF]: those times bound SNC's single-node crash-recovery path at 1M objects, replay included. The
  server log does not isolate the `resume` pass (UNRESOLVED), so R14's unmeasured resume cost and lab test L2
  (`docs/EVIDENCE.md`) are not closed by it.
- **Not shown:** that the edge holds as a verdict (both pairs UNRESOLVED: no baseline recovery exists to compare);
  anything about single-object execution (B1), replication, multi-node, timers or activation.
- **B1 cannot change section 3 while B2 stays UNRESOLVED** [INF, from the frozen table; Codex: correct]: every B1
  outcome lands in the same "no Track B conclusion" row, and a B1 PASS against PostgreSQL is capped at NARROW. It
  could still give useful evidence about state-native single-object execution, which nothing else has measured. Its cost is larger than one session: no B1 runner exists, and the PostgreSQL screens PG-01..12
  were never run [FACT].
- **Agent runtime:** nothing beyond plain DBOS within AR-1's scope [FACT, Codex]; Track A's formal row 1.

### 4.3 What SNC provides that competitors cannot readily reproduce

The plan's operational definition (section 5, item 3): a guarantee a competitor cannot meet within L without changing
its engine, or a Track B PASS no documented baseline configuration closes.

- **Track A:** none. On the row-2 diagnostic, every competitor met every guarantee within L without an engine change
  [FACT].
- **Track B:** none established. There is no PASS. The B2 capacity gap is the only candidate, and it is UNRESOLVED.
  Whether another documented configuration would close it is UNRESOLVED: only the 12 pre-registered configurations per
  baseline were screened, and Codex bars post-result substitution (#232, #244).

### 4.4 Engineering effort for each direction

Effort figures are **HYP**, orders of magnitude built from the records named, not plans. Line counts are `wc -l`.

| Direction | What it still needs [FACT: the records] | Effort [HYP] | Main risk [INF] |
|---|---|---|---|
| **Full state-native OS** | At minimum, replication before anything is deployable (custom protocol HOLD; raft-rs HOLD, #181). Then the open durability items (D-02, R-23, O-FLOOR, L-1; Y4, Y6c-2, Y7, Y9-T, Y10, E32, W-1, W-2 not accepted); recorded C++ gaps (AFR-F-01 WAL damage handling; AFR-F-04 authority as an in-memory belief, with stale reads from a cut-off primary; unbounded standby receive, `AFR_001_INVENTORY.md`); timers, dormant activation, memory beyond RAM, security, multi-tenancy (scope-frozen); the Rust implementation per SNC-ADR-RUST-001, against a C++ reference of about 19,000 lines in `src/` and `include/` (25,000 with `tools/`) and about 34,000 lines of tests | many agent-months, dozens of cody decisions, several R640 sessions per milestone | Large cost with no customer and no verdict that the core advantage holds; B1's prior predicts a small per-operation margin |
| **Focused agent runtime (S1)** | A runtime that does more than DBOS plus 284 lines, then the product gate (7.2) | agent-weeks to agent-months | Codex already advised against duplicating DBOS; Track A says the guarantees are reachable on existing engines |
| **SDK over an existing engine** | The step-1→step-2 additions per engine (part of the 212-310-line arms; not separately measured), packaging, docs, versioning against each engine release, then the product gate | agent-days to build; ongoing upkeep per engine | Thin differentiation: a team that knows the failure modes can write the same additions. Value depends on demand, which is unmeasured |
| **Hybrid** (agent layer on SNC's core) | The full-OS list plus the SDK list, and its own design | the sum of both | Needs both tracks to support it; neither does |
| **Recommended: preserve and check demand** | The R640 archive; cody's conversations; a short record of the answers | a few cody-hours; under one agent-day to record | Momentum and opportunity cost (section 5) |

### 4.5 Do the benefits justify the complexity?

Not on this evidence [INF]. The plan's measure of complexity was the operations rubric (Track A W6), which was not
run, so this is the report's own judgment, not a measured answer. The one measured SNC edge (B2 settlement capacity on
one node) needs at least replication before anyone could rely on it, and its verdict is UNRESOLVED. The agent-layer
directions face measured evidence that their guarantees are reachable on existing engines with little code once
targeted. Neither meets the bar the plan set: a verdict under frozen criteria plus a function competitors cannot
readily reproduce.

## 5. Attempts to break this recommendation

| Challenge | Answer |
|---|---|
| "No conclusion is not a negative result. B2 shows a real 3.9x to 15.6x edge; pausing throws it away." | Nothing is thrown away: all evidence and code stay. The edge is real as measured [FACT], but it is single-node, without replication, against baselines doing more work (Restate journals arbitrary code and runs handlers in a separate SDK process; SNC keeps every entity in RAM, and RAM per entity was not measured). Even a clean Track B PASS would only have supported "continued research", "not a full OS" (plan section 6) |
| "The baselines were weak, so the edge is inflated." | Partly unresolved, and it cuts toward this recommendation. OB-02's 30 s closed-loop screen committed 48,921 debits/s [FACT], but a screen counts debits only and "decides nothing about B2"; settlement was its limit [INF, `B2_OUTBOX_RESULT.md`], and its worker stall is unexplained. Restate's acknowledgement alone took 19.4 ms at p50 [FACT], and its probe read is an invocation that took milliseconds even lightly loaded in TB-1's container check [INF, TB-1]; about 48 calls were in flight over 512 connections at 2,500 ops/s [INF, derived as in TB-1], so client concurrency was not the limit. Whether a differently built baseline would close the gap is UNRESOLVED, and testing it would need new, pre-registered criteria. That uncertainty is one more reason not to build on the B2 edge |
| "Run B1, then decide." | B1 cannot move the Track B outcome while B2 is UNRESOLVED (4.2), its best outcome against PostgreSQL is NARROW, and it needs a runner and screens that do not exist. It could still inform single-object execution, so section 7 asks for it to be deferred, not cancelled |
| "AR-1's NARROW pre-registered an SDK, Codex called it serious, and step-1 arms fail. Build the SDK." | This is the strongest counter-case, and it is why the demand check is aimed at the SDK first. Against it: the additions are small (N 0-18) once the failure modes are known; SNC's own arm failed O-4.calls and cannot do O-5, so SNC has no working layer to ship today; and no recorded customer has asked for one (an evidence gap, not proof of no demand). Codex: no SDK pivot from Track A alone |
| "Commit to the full OS anyway; it is the original vision." | Nothing measured supports it yet, and its cost is the largest. The vision and its research stay in the repository (`FUTURE_ARCHITECTURE.md`, `STATE_NATIVE_COMPUTING_LINEAGE.md`); pausing is not abandoning. Plan section 6: "No result is a decision to abandon the original OS" |
| "Start Rust now while the design is fresh." | The ADR's trigger is not met (open durability items, contracts not frozen), and Rust work without a direction builds the most expensive option by default |
| "The demand check may be impossible for cody to run." | UNRESOLVED: this report does not know cody's access to potential users. If it cannot run, decision 1 still stands on its own |
| "This reads as a stop." | It is what the pre-registered rules give. STOP was always an acceptable outcome (`docs/EXPERIMENTAL_VALIDATION.md`); this is not even a STOP, only no new commitment, with every decision left reversible |

## 6. Limits of the evidence (stated, not resolved)

**Track B**
- **Power-loss protection** of the R640's Samsung SSD is UNVERIFIED (`TB0_RESULT.md`); no power-cut test was run.
- **Not like-for-like** [FACT, plan 4.2 and 4.3 equivalence tables]: SNC's 64-byte binary protocol and mature client
  against HTTP/1.1 and libpq; Restate's handlers in a separate process; SNC and the outbox acknowledge at the debit,
  Restate at the handler's end; SNC holds all entities in RAM, the others on disk with a cache. Only full settlement
  decided.
- **Plan 4.3 measurements not taken** [FACT: absent from the B2 results]: RAM and disk per million entities, the Zipf
  0.99 point, Restate's SDK-on-spare-cores sensitivity run, and drain rate and settle lag.
- **Restate's probe read** likely misses at any rate with g = 1 ms (TB-1, INF); its unloaded R640 read latency was not
  measured.
- **Recovery comparisons are unavailable** for both B2 pairs (I1). SNC's recovery is one valid attempt; two earlier
  attempts are harness-invalid and stay recorded; the polling deviation is disclosed (Codex: non-material).
- **B1 was never run**; SNC's single-object advantage over a competent engine is unmeasured.
- **OB-02's worker stall** is UNRESOLVED; its capacity lies between 5,000 (one bisection pass) and 10,000 (fail). The
  outbox reconciliation and the SNC recovery judge cannot be re-run from GitHub until the raw evidence is archived.
  The recovery check validates acknowledged-write bounds and conservation, not each in-doubt operation's identity.
- **One host, one node, 8 server cores** (PILOT-L). Nothing here speaks to replication or multi-node behaviour.

**Track A and AR-1**
- Performance and operations were not measured (W6), so criterion 5's complexity measure is missing.
- T-N exactly-once rests on the owner's answer; O-5 rests on 20 runs per competitor; one scenario family; checker
  adequacy was not re-run for the counted campaign.
- AR-1: one VM; three clauses thinly exercised (1, 3 and 9 runs); plain step 2 written knowing the checker; the
  determinism-divergence finding is open.

**SNC and the rest**
- Recorded unfixed C++ gaps: AFR-F-01 WAL damage handling (`docs/STATUS.md`), AFR-F-04 and stale reads from a cut-off
  primary, unbounded standby receive (`docs/AFR_001_INVENTORY.md`), no authentication on control messages.
- **Commercial demand is undocumented, not shown absent.** No buyer discovery is recorded (product gate 7.2 step 3
  never ran). This is an evidence gap: it does not show that no buyer has the problem.
- Effort figures in 4.4 are HYP.

## 7. What cody decides: three separate decisions

Codex asked for these to be put separately, never as one approval. Each has its own recommendation.

1. **Pause new implementation commitments pending demand validation?** Recommendation: **yes.** No full-OS build-out,
   agent-runtime build, SDK build or hybrid starts until the demand investigation reports, or until cody decides
   otherwise. It costs nothing and keeps every option open; the evidence supports no build today (section 3).
2. **Defer or cancel B1?** Recommendation: **defer** (Codex's recommendation). B1 was authorized under P-B ("run B1 then
   B2", `docs/handoff/PR186_Owner_Decisions.md`) and never ran; no record drops it (section 9). It cannot change the
   formal Track B row while B2 stays UNRESOLVED, but it is the only planned measurement of state-native single-object
   execution against a competent engine. Deferring costs nothing; cancelling throws that option away. A deferred B1
   would still need a runner, the PostgreSQL screens and its own R640 go before it ran.
3. **Authorize the demand investigation and its preregistered criteria?** Recommendation: **yes, time-boxed, once
   cody has set the criteria in section 8 before the first interview** (OD-P5). The numbers there are proposals, not
   approved criteria.

Not decided by any of these: any change to recorded verdicts, frozen criteria, accepted ADRs or contracts (R2′, R9,
D-06, the Y-items), any run, and any production dependency. No new engineering scope.

## 8. The demand investigation (a proposal; every number is PROPOSED)

cody approves the sample, the target customers, the pass/fail thresholds and the evidence requirements before the
first interview (OD-P5; Codex's review of #246, section 4).

**Target customers (PROPOSED):** people who build or operate agent, workflow or high-throughput entity systems in
production.

**Sample and time box (PROPOSED, HYP):** at least five interviews within four weeks of cody's go.

**What each interview records, separately for each problem area:**
1. enterprise decision provenance and auditability;
2. reliable agent execution and tool-effect safety;
3. high-throughput durable entity processing (the B2 edge: durable state and messaging between many small entities,
   settled within about 10 ms at tens of thousands of ops/s on one machine);
4. which of these the person's current stack (DBOS, Restate, Temporal, PostgreSQL, LangGraph, their own) already
   solves adequately.

**Evidence that counts (PROPOSED):** a concrete operating failure or limit, its measurable cost, what is spent on it
today, and willingness to adopt or pay. General interest in agents or durability does not count.

**Pass threshold (PROPOSED):** at least two interviewees name, in the same problem area, a current need with that
evidence that their existing stack does not meet. Areas are reported separately, so a pass in one says nothing for
the others.

## 9. Review record

The independent review's findings and how each was handled:
- **Applied:** line counts restated as N and whole-arm totals (M1); step-1 failure rates, checker knowledge and
  Codex's "serious candidate" added (M2); B1's P-B authorization, missing runner and screens, and cancellation as
  cody's decision (M3); demand thresholds pre-registered per OD-P5, substrate question separated (M4);
  SNC-ADR-PRODUCT-001 and OD-P2 stated as unchanged (M5); outbox wording from Codex (M6); missing plan 4.3
  measurements (M7); criterion 5 labelled as judgment without the rubric (M8); citations, labels and wording in the
  minor items 9-25 (source of 0.87x/0.91x, code-size count, resume as INF, B1 claim as INF with its condition, row 1
  wording, section 3 as a derivation, in-flight count, screen comparison, gap sources, table reference, added limits,
  effort-before-demand claim removed, diagnostic label, HYP label, replication as the minimum, a four-direction
  matrix, archive timing).
- **UNRESOLVED, for Codex:**
  1. *Which B2 baseline gates.* **RESOLVED by Codex (review of #246, 2.A):** Restate RS-02 is the formal B2 gating
     baseline; OB-02 is diagnostic, and its UNRESOLVED result stays recorded. Section 3 does not change.
  2. *Whether P-B's B1 authorization survives* Codex's "No additional R640 tests are authorized by this review". B1's
     status is now its own owner decision (section 7, decision 2), so the report does not depend on the answer.
  3. *Track B caps.* Plan section 7 set two R640 sessions plus one rerun per benchmark, and 9 agent-days of harness
     work. About ten R640 sessions ran (TB-0, TB-1, two screens, Restate B2, two SNC B2 sessions, outbox B2, the
     outbox check, SNC recovery), each with cody's go on its own card. No record found here states that the cap was
     formally extended.
  4. *Whether the 1.54 s serve time includes the `resume` pass.* The server log does not say.
  5. *Records gap: why B1 did not run.* The Garnet exclusion (2026-12-02) changed B1's baseline, not its status; the
     PostgreSQL B1 baseline was built (#209). No handoff, criteria or result record from #208 onward drops or defers
     B1. Section 7 therefore puts defer-or-cancel to cody as a separate decision.
- **Codex's review of #246** (`docs/handoff/PR246_Codex_Review.md`): technical conclusions accepted; corrections A
  (RS-02 gates B2), B (undocumented demand is an evidence gap, not absent demand) and C (B1 as a separate decision,
  defer recommended) applied; demand thresholds marked as proposals; the three owner decisions separated (section 7).
