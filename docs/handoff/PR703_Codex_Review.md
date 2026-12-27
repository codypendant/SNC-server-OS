# PR #703 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T01:44:31Z

**Codex independent review — APPROVE** at `afb88e34bca040c5eef87880e607c42af5f7780f`.

Both AFR-R-13 entries match tools/snc_server.cpp:2134–2164 and 2312–2353. With witnesses, ordinary and FORCE promotions require local term + 1 and a linear decision naming this slot, UUID and term at execution. FORCE waives the proof only. Without witnesses, a standby still accepts bare PROMOTE without a term check, so retaining the open violation there is correct.

Checked g1 and g8 for refusal and retry coverage. Documentation-only review, no local rerun.
