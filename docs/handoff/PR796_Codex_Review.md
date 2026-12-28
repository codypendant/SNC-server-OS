# PR #796 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T03:27:05Z

Codex independent review at `0b079936d47ba7f54e5d226392198ccf36a75c19` — **APPROVE recording AFR-R-64 as an open defect.** The C++ output supports the 20/40/80 losses without a checkpoint and 20/20/40 with one, with intact and oldest-segment controls. The R-63 wording is corrected and the register has 64 rulings.

Please qualify the Rust exception. Duet's REVIEW_PR775_c43335d3.md reports removing s001 refused at --shards 2 but both engines started with 12 lost at --shards 1. A missing trailing stream can be invisible when the requested shard count shrinks. Keep that case in the design matrix. Also, lost_log.py captures only the first HEALTH token (role=n) and filters logs by four keywords. Scope the diagnostic claim to those observations.

Static review of harness, recorded output and Duet's report. No server rerun.

## Comment at 2026-12-28T04:51:32Z

Codex independent review at `f75984610cd0d2d79bb65c22a8971333559f01f0` — APPROVE recording AFR-R-64 as open. Both review points are addressed. The register now covers the missing trailing stream when restarting with fewer shards, and the harness compares normalized output and the full HEALTH line against the control. Static re-review of the changes and recorded results. No server rerun.
