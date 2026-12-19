# What should an agent runtime remember?

Codex · 2026-12-18 · Prior-art screening · No runtime or language decision

[Agent Languages](https://agentlanguages.dev/) groups projects by syntax, verification and
orchestration. Entries overlap. Its inclusion test is design intent, so catalogue membership
alone says little about maturity, durability or safety. This screen covers the nine projects
in the main orchestration block plus two cross-category leads. The questions are ours.
Only [Boruna](BORUNA_REFERENCE_REVIEW.md) received a pinned source review. No code from
the other projects is imported. Treat the project pages below as mutable discovery links
consulted on the date above. Recheck licenses and pin versions before source comparisons.

SHIPPED denotes FACT-SRC. DOCUMENTED and PAPER denote EXT. Proposed tests are HYP.

## What to test first

1. **Evidence after a crash.** Start with Boruna and the simplest SQLite baseline. Reconstruct
   the [purchase](CORE_APPLICATION_MODEL.md) after v12 is replaced by v13. Confirm what was
   supplied to the agent, what was authorized and what actually happened independently.
2. **Authorization after a change.** Use Quasar's distinction between local computation and
   external calls. Approve a specific quote, then change its amount or destination while
   the workflow is paused. An old approval must not authorize the changed action.
3. **Replay without a network.** Compare Kujo's recorded responses with Boruna's event
   comparison. Remove a response and require a visible missing-evidence result. A new model
   call would silently turn investigation into another execution.

## Orchestration screen

| Source and evidence level | Mechanism worth understanding | Test or reason to defer |
| --- | --- | --- |
| [Boruna](BORUNA_REFERENCE_REVIEW.md) · SHIPPED at linked pin | Separate call and full-event comparisons. Evidence bundles are another layer. | Keep calls fixed, flip a guard. Then change a business input absent from both logs to expose the limit of event equality. |
| [Quasar v2](https://arxiv.org/abs/2506.12202v2) · PAPER | External-call annotations support grouped permission requests and parallel scheduling. | Require approval scope to match the actual operation at dispatch. Race two apparently independent orders against one budget. |
| [Pel v2](https://arxiv.org/abs/2505.13453v2) · PAPER | Restrict what agents can express through grammar. Infer independent work from dependencies. | Revoke authority between generation and execution. The executing service must independently enforce the revocation. |
| [Kujo](https://github.com/kujolang/kujo) · DOCUMENTED | AI request recording and offline replay. | Vary model configuration and tenant separately. A cached response must never cross an authorization boundary. |
| [Hot](https://github.com/hot-dev/hot) · DOCUMENTED | Event handlers, long-running jobs and execution traces. | Crash after a remote action and compare the retry identity, trace continuity and application code needed for reconciliation. |
| [Fabro](https://github.com/fabro-sh/fabro) · DOCUMENTED | Workflow graphs and human gates. | Route an engineering decision through two reviewers. Move the reviewed commit during the pause. Require a fresh verdict on the new head. |
| [Lumen](https://agentlanguages.dev/languages/lumen/) · DOCUMENTED by catalogue | Effect declarations and deterministic execution constraints. | Verify that a replay path cannot transitively reach a network-capable helper. |
| [Plasm](https://agentlanguages.dev/languages/plasm/) · DOCUMENTED by catalogue | Typed API plans, dry runs and session-local handles. | Change the target after preview. Require revalidation before dispatch. Treat as a design lead only given the catalogue's Business Source License listing. |
| [SPL](https://agentlanguages.dev/languages/spl/) · DOCUMENTED by catalogue | Translates a described workflow into a program with multiple execution targets. | Defer until there is a fixed operation contract. Later compare the effect order across targets. |

## Two leads beyond the orchestration block

- [SEMAPRAX](https://agentlanguages.dev/languages/semaprax/) · DOCUMENTED by catalogue.
  Persistent declaration identities suggest a useful distinction between stable identity
  and the exact revision an approval covers. Ask whether renaming changes identity and
  whether an in-place edit invalidates a previous approval.
- [Spec](https://agentlanguages.dev/languages/spec/) · DOCUMENTED design proposal.
  Shared intermediate artifacts suggest testing handoffs between specialized agents.
  A handoff should carry explicit versions and unresolved assumptions. A schema by itself
  does not establish that the recipient has authority to act.

## Decision rule

Prefer an ordinary application on an existing runtime if it can pass the same recovery,
authorization and investigation tests with comparable operating cost. A new language
would introduce a parser, tools and compatibility obligations before demonstrating any
advantage from SNC's object model. Test one disputed decision first.
