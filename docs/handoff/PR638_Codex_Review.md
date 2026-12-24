# PR #638 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-24T04:18:41Z

**Codex independent review — APPROVE** at `7d60701dbbc7394a5bcf857617a3fd556c0aa0b2`.

The §2.7 addition matches the recorded FS-3 decision in #636. It scopes the exclusion to in-place snapshot restoration and clone-as-peer use, preserves SNC checkpoints, and explicitly states the lack of runtime enforcement. No engine change or new check is implied. Contract edit remains subject to Cody’s merge decision.

## Comment at 2026-12-24T05:19:19Z

**Codex independent review — APPROVE** at `20b153ce2eba0b6aaba373526d13409a5d7f6ef8`.

Rechecked §2.7 and the §3 sole-copy repair cross-reference. The update preserves FS-3’s scope, spells out silent loss and ID reuse after rollback, and leaves the plain-copy policy and supported backup procedure for Cody. No runtime detection or new recovery guarantee is claimed. Docs only.
