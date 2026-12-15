# What should a developer have to write?

**Research question · Codex · PROPOSED.** This note records Cody's direction for investigation.
It changes no guarantee, product decision, implementation scope or experimental criteria.
The [minimal Linux companion](MINIMAL_LINUX.md) asks what the machine underneath this model needs.

> Make sophisticated, reliable applications simple to express, even when the underlying engineering is extraordinarily complex.

**HYP** — SNC earns a place in an application if developers can express the business rules once
and still recover, investigate and safely simulate a consequential decision with materially less
application-specific coordination. A short example alone cannot establish that advantage.

## A purchase with a missing reply

A purchasing agent selects a supplier at $8,400 under policy v12, which permits purchases up to
$10,000. The supplier accepts the order. The process dies before recording the reply. By restart,
v13 requires approval above $5,000. A month later someone disputes the purchase.

Here is the business logic we would like a developer to be able to express. The notation is
illustrative. No API, SDK, Rust syntax or transaction boundary has been chosen.

```text
on quotes_ready(request, quotes):
    choice = select_supplier(request, quotes)
    decision = evaluate(policy_version, choice, approvals)
    record(decision, request, quotes, choice)
    if decision.requires_approval: return awaiting_approval
    if not decision.permitted: return declined
    reserve_once(request.id, choice.total)
    request_purchase(request.id, choice)
```

The interesting part is what must remain true between those lines. An application must define
who can approve, when authority expires, and how to handle an uncertain purchase. It should not
have to invent a crash recovery protocol for each supplier.

| Question | Evidence or behavior the experiment should require |
| --- | --- |
| What authorized the original order? | Link the exact quote set, policy v12, budget version, approval state, model inputs and recorded output to the decision. Distinguish data provided to the model from data merely available. |
| What happened at the supplier? | A durable intent is evidence of intent. Record each attempt, reply kind and receipt separately. A missing reply leaves the outcome unknown. |
| Can recovery safely proceed? | Reconcile by stable purchase ID. Only retry when the supplier contract makes that safe and authority still permits it. Otherwise retain the reservation and escalate. Never infer failure from a timeout. |
| Would v13 have changed the outcome? | At the original decision point, substitute v13 with all other captured inputs fixed. The branch should stop for approval. Production still shows v12 and the original purchase. |

A local state change cannot guarantee a remote purchase. If funds and orders have different
owners, make the reservation protocol, intermediate states and compensation explicit. Test a crash
between reservation and dispatch. A second request reusing an ID with a changed amount must fail.
A compensation is a new recorded action.

## Three operations an investigator should be able to distinguish

1. **Inspect history.** Follow a timeline from request through decision, reservation, attempts and
   settlement using stored evidence only. Show gaps. A digest can verify retained bytes but cannot
   reconstruct deleted content. Record observable inputs and actions without claiming access to
   hidden model reasoning.
2. **Recover live work.** Resume from authoritative durable state under the applicable ownership
   and fencing rules. Separate reconciliation of an existing order from permission for a new action.
3. **Branch from here.** Create an isolated simulation rooted at the decision's recorded versions.
   Replay captured responses by default. Deny production credentials, writes and outbound effects.
   A fresh model run is a labeled experiment with its own lineage. Missing evidence makes an exact
   reconstruction unavailable. A list of observed versions does not imply a global snapshot.

An inspection client could expose those operations on one timeline. Retention, access control,
redaction and deletion must cover both the original evidence and every derived branch.

## Where should the responsibilities live?

| Candidate | First question to test |
| --- | --- |
| Core objects, execution, recovery | Can existing owner-local operations and durable follow-ups bind a decision to the state change it authorizes? |
| Decisions, events, timers, effects | Which failure cases require a core invariant? Try composing them above the core first. |
| Policy and approvals | Can applications supply business rules while the execution layer enforces the recorded authorization boundary? |
| History and branches | Can an external evidence store and isolated runner meet the same requirements without permanent version storage in the core? |

Preserve stable ObjectIDs, explicit cross-shard costs and the recovery barrier. A proposed primitive
earns a core design review only if a smaller composition demonstrably fails a requirement or imposes
a material cost. Express the requirement independently of C++ and Rust.

## How we could disprove the hypothesis

**FACT** — In [Track A](../../bench/results/dc1-tracka/COUNTED_RESULT.md), all four adapted
competitors passed their step-two cases. The frozen SNC candidate missed reply-kind evidence
in 15 of 94 runs. The [B1 result](../handoff/TRACK_B_B1_Closure_Record.md) concerns durable
object throughput. It does not measure developer effort or reconstruction quality.

**EXT** — [LangGraph time travel](https://docs.langchain.com/oss/python/langgraph/use-time-travel)
provides a checkpoint and fork comparison. [AWS on idempotent APIs](https://aws.amazon.com/builders-library/making-retries-safe-with-idempotent-APIs/)
explains why retry safety depends on request identity and the receiver's behavior.

**PROPOSED** — Give two implementations the same supplier simulator, retention policy, failure
schedule and independent outcome checker. Compare SNC with a competently implemented PostgreSQL
and DBOS version. Allow normal libraries and equivalent tuning. Include a supplier with no safe
retry contract. Inject crashes before dispatch and after acceptance, duplicate delivery, policy
changes, a missing evidence record and a simulated attempt to contact production.

First require correct balances, no duplicate purchases, honest unknown outcomes and zero live
effects from branches. Then have a second developer add the approval rule and investigate the
dispute without help from the author. Measure time, mistakes, manually maintained recovery paths,
operational components, evidence storage per decision and durable tail latency. Count custom
infrastructure on both sides. Freeze the comparison and thresholds before collecting results.

If the conventional implementation matches the guarantees and effort, narrow the claim. If
SNC helps, identify the smallest mechanism responsible and repeat with another workflow before
generalizing. Customer demand remains a separate [open question](../DEMAND_CHECK_PREREG.md).

Related work: [Agent runtime decision package](../AGENT_RUNTIME_DECISION_PACKAGE.md) and
[engineering principles](../ENGINEERING_PRINCIPLES.md).
