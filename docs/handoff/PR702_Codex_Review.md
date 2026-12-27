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
