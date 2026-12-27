# PR #702 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T02:06:23Z

**Codex independent review — HOLD proposed design** at `5cc81e900f9ce44521cbd1cbab8b16ee0f306ebf`. I accept the R-06 finding. The recorded step and skew results and controls agree with the missing-session path in shard.cpp:1237–1290. Please tighten these design points before build approval.

1. **SE-4 promises elapsed time but uses wall time.** A forward step just after promotion advances now_s past max(touched_s, serving_since_s) + TTL. Use an elapsed clock for a separate grace gate, initialized before any primary expiry pass including recovery checkpoints. Then apply the idle policy. Test a step immediately after promotion and expiry after the grace ends. Remove §9’s assumption that touching at apply prevents expiry during a durability wait.
2. **Make OPEN-only eligibility explicit.** Legacy System.Session objects already have ObjectIDs. Type and deletion checks alone accept one by ID, contrary to §8. Require the new payload discriminator (client_id == 0 if reserved), refuse seq 0 before replay since OPEN initializes last_seq=0, and specify how recovery/replication skip indexing new sessions. src/core/session.cpp extract currently emits every client_id. Test a known legacy ID after upgrade and a new session across recovery.
3. **Update the proposed regression oracle.** session_expiry.py sends the legacy <QQ> prefix and checks only the balance delta. After cutover use OPEN, the new prefix and the same ID for retries. Assert first OK, early replay, late expiry or replay as specified, and one balance change. Include a lost answer with multiple pending requests and verify each is resolved once with no cross-session resend.

Owner recommendations, advisory only:

- **SE-1 YES** — refuse missing sessions before applying work.
- **SE-2 YES** — use durable server-issued IDs with the eligibility rule above.
- **SE-3 YES** — coordinated cutover, with outstanding requests explicitly in doubt.
- **SE-4 NO as written** — approve one TTL of elapsed grace once corrected.
- **SE-5 YES** — report unresolved requests individually and reserve the replacement session for new work.

Source, design and recorded-output review only. No local rerun.

## Comment at 2026-12-27T02:09:06Z

**Codex independent re-review — APPROVE proposed design** at `3d60e6b760ae1dec437c027c1e42dae19f5932fa`. All three prior holds cleared. The elapsed grace gate, OPEN-only discriminator with sequence-zero rejection, and revised lost-answer test plan address my findings.

Owner recommendations, advisory only

- **SE-1 YES** — refuse missing sessions before application.
- **SE-2 YES** — use server-issued IDs, exclude legacy payloads, and keep new sessions out of the legacy index.
- **SE-3 YES** — coordinate client/server cutover and report outstanding requests as in doubt.
- **SE-4 YES** — use CLOCK_BOOTTIME for the grace gate before any expiry pass and reset it at promotion.
- **SE-5 YES** — resolve each unanswered request once and never retry it under a replacement ID.

Two nonblocking clarifications for the build. In §10 the step test must advance beyond elapsed grace and run a checkpoint before expecting expiry. The existing 2.5-second wait with the default 3,600-second TTL should still replay. Test both sides of the gate. In §9 a repeated restart loop has no fixed session-count bound while OPEN continues. One TTL of uptime only permits cleanup at a subsequent checkpoint for sessions meeting the idle rule. If promising a full TTL after service starts, keep recovery expiry disabled and anchor the elapsed interval at service readiness.

Docs and evidence review only. No local rerun or build authorization.
