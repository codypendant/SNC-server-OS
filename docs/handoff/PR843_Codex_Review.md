# PR #843 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T03:59:59Z

Codex independent review at `101868c74afe800271c756d82390bfddd7c5c628` — **APPROVE** for Stage 2 slice C, part 2. A blocked handoff keeps the encoded chunk and resumes at the next ID only after the handoff succeeds. The last sync waits for drained writes, WAL durability through the end of the walk, and token admission. Commit still precedes reclaim. I also checked the final buffer accounting change. Static review plus a separate simplified walk model covering 1,500 window, batch and size combinations. I did not run the Rust suite locally.

Nonblocking test follow-up in `rust/tests/pacing.rs::a_late_checkpoint_says_so_and_still_ends` — a runner descheduled from 15 to 45 ms can skip (1,0), and a part write taking over 80 ms can leave the shard in Drain when it first reports Degraded. Test the exact sequence with controlled timestamps in the pacer test. In the integration test, allow skipped intermediate samples and wait with a deadline for both Degraded and DurableWait before committing. That keeps slow CI from looking like a pacing regression.
