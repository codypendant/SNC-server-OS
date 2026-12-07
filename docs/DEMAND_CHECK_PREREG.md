# SNC demand check: preregistration (PROPOSED revision 2, authorizes nothing)

**Status: PROPOSED, for Codex's review and cody's approval.** Every number below is PROPOSED. **No interview, outreach
or contact starts until cody approves the criteria** (owner decision 3, `docs/handoff/DIRECTION_Owner_Decisions_20261207.md`;
OD-P5: thresholds are set before any result). This document starts no engineering work and changes no ADR, contract,
verdict or criterion.

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT, EXT (external, cited), INF, HYP, PROPOSED.

**Revision 2** applies Codex's refinements from the review of #247 (`docs/handoff/PR247_Codex_Review.md`): per-area
denominators and counts (A, sections 3 and 5), stronger privacy (B, section 6), and append-only corrections (C,
section 6). Revision 1 was merged as 55c41d0.

## 1. Question

Does a sufficiently valuable, hard-to-reproduce customer problem exist that SNC's measured strengths could address,
and that established infrastructure does not already solve adequately? (Codex's review of #246, sections 3 and 4.)

The repository holds no recorded buyer evidence [FACT: product gate 7.2 step 3 never ran]. That is an evidence gap,
not evidence that demand is absent. This check is meant to fill the gap in either direction.

## 2. Problem areas, judged separately

| Area | What it asks | SNC evidence behind it [FACT] |
|---|---|---|
| **P1 Decision provenance and auditability** | Do teams need to reconstruct why an agent acted (inputs, policy, approval, attempts, outcome), and does their stack fail them? | Track A O-4; four engines met it once targeted |
| **P2 Reliable agent execution and tool-effect safety** | Do teams lose work, repeat side effects or mishandle unknown outcomes after crashes? | Track A O-1 to O-3; step-1 arms failed 28-43 of 114 runs, step-2 arms 0 |
| **P3 High-throughput durable entity processing** | Do teams need durable state and messaging between many small entities, settled within about 10 ms, at tens of thousands of ops/s per machine? | B2: SNC 39,132 settled ops/s at 10 ms p99; RS-02 below 2,500 (pair UNRESOLVED) |
| **P4 Already solved** (control) | For each of P1-P3: does the person's current stack (DBOS, Restate, Temporal, PostgreSQL, LangGraph, their own) already solve it adequately? | none: this is what disconfirms |

A pass in one area says nothing about another. P4 answers count against the area they concern.

## 3. Who counts (PROPOSED)

- **Qualifying interviewee:** someone who builds or operates, in production, an agent, workflow or high-throughput
  entity system, and can speak to its failures and costs.
- **Not counted:** anyone involved in SNC; anyone who has not run such a system in production; a second person from
  an organization already counted for the same area (one organization, one vote per area).
- **Sample:** at least **5** qualifying interviews, aiming for **8**. Aim for at least **3** qualifying organizations
  exposed to each of P1-P3.
- **Exposed to an area:** the organization was asked that area's questions and runs a system to which the area
  applies. Each area has its own denominator; the overall count does not stand in for it.
- **Time box:** **4 weeks** from cody's approval. The check ends at the time box whatever the count.

## 4. How interviews run (PROPOSED)

- Ask about **past behaviour and real incidents, not hypotheticals or opinions about SNC** [EXT: R. Fitzpatrick, *The
  Mom Test*, 2013, on asking about past specifics rather than future intent]. No SNC pitch before the evidence
  questions are done.
- Core questions, per area:
  1. When did this last go wrong, and what happened?
  2. What did it cost (hours, incidents, money, customers), and how do you know?
  3. What do you use today, and what do you spend on it?
  4. What have you tried that did not work?
  5. If something fixed it, what would you do next (trial, pilot, budget, introduce a buyer)?
- Notes are written the same day into the record template (section 6).

## 5. Evidence grades and thresholds (PROPOSED)

| Grade | Meaning | Counts? |
|---|---|---|
| **E3** | A concrete recent incident or limit, a stated cost or current spend, and the current stack shown not to solve it | yes |
| **E2** | A concrete incident or limit, cost only estimated | yes, as support |
| **E1** | General interest, opinion, or "would be nice" | **no** |
| **E0** | Their stack already solves it adequately (P4) | counts against the area |

**Per area, reported for each of P1, P2 and P3 separately:**

| Count | P1 | P2 | P3 |
|---|---|---|---|
| Qualifying organizations exposed to the area | | | |
| with E0 (already solved) / E1 / E2 / E3 | | | |
| with an actual trial, pilot, buyer introduction or budget-related next step | | | |

- **PASS:** at least **2 organizations** report the need at E2 or above, **at least one at E3**, and at least one names
  a concrete next step (trial, pilot, budget line, or an introduction to the person who pays). Willingness alone, with
  no step, does not count.
- **FAIL:** the time box ends with at least 5 qualifying interviews overall **and at least 3 qualifying
  organizations exposed to that area**, and the PASS condition is not met.
- **UNRESOLVED:** otherwise: fewer than 5 qualifying interviews overall, or fewer than 3 organizations exposed to the
  area without a PASS. An area is never reported as FAIL because the overall count was reached while that area had
  too little coverage. UNRESOLVED is reported as such, never as FAIL or PASS.

**What each outcome supports (fixed before any interview):**
- P1 or P2 PASS: reopening the SDK or provenance-layer question, with its own plan and criteria for cody.
- P3 PASS: reopening the substrate question, including the deferred B1, with its own plan for cody.
- FAIL or UNRESOLVED: recorded; the pause (owner decision 1) stays.
- No outcome authorizes any build. Every next step is cody's own decision.

## 6. Records, privacy and corrections (PROPOSED)

The repository is public. Even without names, a combination of exact dates, organization size, technical stack,
incident details and financial impact can identify an interviewee.

**Kept outside Git** (cody's own private storage):
- the source notes of every interview;
- the mapping from anonymous id to person and organization;
- each interviewee's permission record: what they agreed may be published, and how long notes may be kept.

**Published in the repository** (`docs/demand/`), only in generalized or redacted form:
- an anonymous id (D-01, D-02, ...), never in interview order if that order could identify someone;
- month only, never the exact date; organization type and a size band; role category;
- the stack by category ("a durable-execution engine", "PostgreSQL"), named only with the interviewee's permission;
- each need with its area, its grade, and the evidence for the grade in generalized words; costs and spend as bands
  (for example "under 10k / 10k-100k / over 100k per year"), never exact figures;
- the P4 answer for every area.

**Never committed** without the interviewee's permission and cody's approval: customer architecture, security
incidents, customer data, or commercially sensitive figures. When a detail cannot be generalized safely, the record
says "withheld" and the grade stands on the off-Git notes.

**Retention:** off-Git notes are kept until cody's decision on the outcome, then for as long as each permission
record allows; they are deleted on an interviewee's request, with the deletion noted (not the content) in the record.

**Corrections, append-only:** the original grade of every need stays in its record. A factual mistake is corrected
by an appended entry that says what changed, why and when, and who made it. A correction that changes an area's
verdict is listed in the summary and goes to Codex. No result is ever rescored silently, and no correction is made to
reach PASS. Every interview is reported, including those that disconfirm.

## 7. Bias and how this check could mislead

- **Confirmation bias** [INF]: the founder runs the interviews. Controls: past-behaviour questions only; grades fixed
  here; P4 recorded for every area; all interviews reported.
- **Sample bias** [INF]: interviewees reached through cody's network may not represent buyers. The summary states how
  each was reached.
- **Small sample** [INF]: 5 to 8 interviews can show that a need exists; they cannot size a market. A PASS is a reason
  to look further, not a demand estimate.
- **Leading the witness** [INF]: describing SNC first invites polite agreement. No pitch before the evidence questions.

## 8. Cost

cody's time for the interviews (about an hour each, HYP); under one agent-day to prepare the template and write the
summary. No engineering, runs, dependencies or R640 work.

## 9. What cody approves before the first interview (one explicit approval)

1. Qualifying interviewees and exclusions (section 3).
2. The five-interview minimum, eight-interview target and four-week time box (section 3).
3. The E0-E3 evidence grades (section 5).
4. The area-specific PASS, FAIL and UNRESOLVED thresholds, including the 3-organization coverage floor (section 5).
5. The record confidentiality, retention and correction rules (section 6).

Each may be changed by cody before the first interview. After it, a change is recorded as an amendment next to this
text, which stays as written. No outreach starts before this approval.
