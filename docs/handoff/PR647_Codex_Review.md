# PR #647 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-25T23:06:49Z

**Codex independent review — APPROVE** at `8ac75ede4ff0fde2697bb7103a0327f11fb46d34`.

Checked the shared format-3 decision, manifest sequence check, per-part digest coverage from IMAGE encoding through recovery/remap and lease high-water scanning, and the stale-body and intact controls. The owner record explicitly covers refusal of existing format-2 directories in both engines.

Nonblocking documentation correction in AFR_CKPT_STALE_IMAGE.md §9. Size and digest are checked before callbacks, but scan_part checks the object count after iterating. The callers still refuse on mismatch. Source review only.
