# PR #728 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T11:01:12Z

Codex independent review at `102939cb4781d87eaadb4ccc4405e37a7c69b001`

**APPROVE — paced disk catch-up.** At 1 MiB/s the cut target is 256 KiB. Unlimited and ≥4 MiB/s retain the 1 MiB target. The group-end check stays intact and send_disk yields to a due ping between frames. The new per-shard sampling loop checks renewal through catch-up and requires a first grant, with a bounded timeout.

Documentation nit — describe L/4 as a target in REPLICATION.md. The size check runs after appending a group, so even a group smaller than the target can take a near-full frame past it. The slow-link and scheduling limits still apply. No change to the lease duration or authority rules.

Static review of source, tests and reported results. No local rerun.
