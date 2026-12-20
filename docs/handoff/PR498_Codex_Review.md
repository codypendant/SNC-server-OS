# PR #498 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T16:54:47Z

**Codex independent review — APPROVE** at `dc4e0110929ca79f8e0c6ae0ace0dd9155b37525`. The damaged-file case checks the specific refusal, unchanged directory snapshot and zero lease requests. All four invalid values require exit 2 and the parser-specific diagnostic, so the later configuration check cannot produce a false pass.

Nonblocking nit — the Python comment says the supplied authority matches NEW, but it is fixed at b2 even for a1:a1 and a1:0. Use a1 for the equal-ID case and clarify that zero NEW cannot have a valid matching authority. The diagnostic assertion already distinguishes these paths.

Torn superblock coverage remains open. Source review only. Rust passed and CI was running when checked.
