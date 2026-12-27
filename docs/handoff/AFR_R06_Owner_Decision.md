# Owner decision: AFR-R-06 session expiry, SE-1 to SE-5

- **Date:** 2026-12-27 02:10:01 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-27
- **Subject:** docs/AFR_SESSION_EXPIRY.md section 0, merged as docs in PR #702 (`41db296f`) after
  Codex and Duet approved head `3d60e6b7`

## What cody said (verbatim)

02:10:01 UTC: "Yes to all 5."

## What the yes answered

The five owner decisions of section 0, SE-1 to SE-5, each with a recommendation of yes from
Claude, Codex and Duet. The coordinator told cody that the yes is also the build go for the
implementation (S1). That reading is the coordinator's, not cody's words.

## What is recorded

| Item | Status |
|---|---|
| SE-1: a sequenced request whose session the owner shard does not hold is refused `E_SESSION_EXPIRED`, never run; its session's unanswered requests are in doubt | ACCEPTED |
| SE-2: sessions opened by `OPEN`, named by a server-issued SessionID (an ObjectID); prefix `{SessionID, seq}` | ACCEPTED |
| SE-3: upgrade is a cutover; old sessions never match; no durable format change | ACCEPTED |
| SE-4: no expiry pass until one TTL of `CLOCK_BOOTTIME` has passed since serving as primary began | ACCEPTED |
| SE-5: clients open sessions lazily per shard and report in doubt after `E_SESSION_EXPIRED`, never resending on a new session | ACCEPTED |
| S1 implementation | Authorized; PR #706 |

Not decided by this yes: guessable SessionIDs (AFR-D-07), sessions across a slot move beyond
"refused when not held" (CORE_CONTRACTS D-3), and closing a session (G-6, not built).
