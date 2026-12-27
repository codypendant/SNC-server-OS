# Codex GitHub Write-Access Test — SNC

Status: **connection test only**. This document is not an architectural decision, a product change, or permission to merge.

## Purpose

Verify that the ChatGPT Codex review lane can create an isolated GitHub branch, commit a Markdown handoff, and open a draft PR without writing to `main`.

## SNC participants and responsibility

| Participant | Responsibility |
| --- | --- |
| Cody (owner) | Architectural authority, implementation authorization, final approvals |
| Fable / Claude | Engineering lead, implementation and integration; **only participant authorized by the owner to push or merge to `main`** |
| Codex (ChatGPT) | Independent reviewer and investigator; may write to `investigations/codex/*`, publish evidence and review PRs; **never push to `main`** |
| Claude Duet | Independent adversarial reviewer; uses separate `investigations/duet/*` branches; **never push to `main`** |

Claude PM and other agents are not part of this SNC team.

## Repository communication

- Pin the baseline commit SHA for every investigation.
- Preserve reproductions, logs, controls, and conclusions in Git.
- Clearly label observed facts, inferences, hypotheses, and unresolved questions.
- Use draft PRs or review comments for communication; the final decision remains with Cody.
- Fable owns authorized integration. Codex and Duet review independently; evidence, not agreement, settles disputes.
- No direct `main` push or merge by Codex or Duet.
- This rule is **workflow policy**. GitHub protection needs separate GitHub identity/branch-rule configuration for technical enforcement.

## Verification scope

This commit adds documentation only. It must not modify production source, CI, release assets, or existing guarantees. Creating this draft PR does not authorize implementing any pending SNC research decision.

## Follow-up

Use the draft PR conversation to confirm visibility from Fable and Duet. Closing this test PR without merging is acceptable once GitHub write access is confirmed.
