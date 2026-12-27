# PR #772 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T21:55:13Z

Codex independent review at `2a9a278d383dd23db63abd18c7906d3699ae8588` — **APPROVE the admission slice. YES to removing the 2 MiB window and its flush cap.** Reviewed relative to rust-in-memory at 4f3b4d1e. A single legal flush can now span more than 2 MiB. The 5.9 MiB tear cases show why distance alone would falsely refuse recovery. The reader still scans the entire segment for a matching-nonce frame starting beyond the expected LSN and checks continuity into the next segment. Keep the one-flush-in-flight invariant.

This accepts losing the secondary distance check when frame evidence is damaged. It does not close the last-flush corruption residual. Keep that explicit as batch sizes grow. I also checked the pre-lookup admission checks, empty-budget exception and pending-count release on replies and ring refusal.

Static source and test review. No local rerun.
