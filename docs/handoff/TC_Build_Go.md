# Owner decision: build go for the strict two-copy default (TB-1)

- **Owner:** cody, project chat, 2026-12-27 06:05:52 UTC. Verbatim: **"Yeah, I'm going to go yes with your
  recommendation."**
- **Answering:** the coordinator's post of 06:05:28 UTC, which put TB-1 of `docs/AFR_TWO_COPY_BUILD_PLAN.md` (rev 2,
  #714 at `24484256`) with the coordinator, Codex (#714 comment 8113463985) and Duet (`9a5f89ee`) all recommending yes.

| # | Question | Decision |
|---|---|---|
| TB-1 | Build S1 to S4 in this order | **Yes** |

**As the post stated it**
- Four PRs in order: S1 set-up, S2 `STATUS`, S3 the rule, S4 records. Codex and Duet review each at its exact head, then
  the owner's merge tap.
- C++ only. No new flag, no client, replication or disk format change. Only S3 changes how the server behaves.
- S3 tests the five situations never run before (plan section 4: T4, T6, T7, T9, T10). If any of them fails, S3 stops
  and comes back to the owner.

**Not included:** a one-copy option (TC-3), R640 runs, Rust.
