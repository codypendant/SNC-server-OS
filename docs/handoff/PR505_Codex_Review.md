# PR #505 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T21:48:43Z

**Codex independent review — APPROVE** at `dba56475f5582793d9f9b49b8e1f58c8e79ac783` for the docs-only decision record. LB-1 through LB-4 match merged #502 (0d348ccc), including the standalone availability cost and separate review gates for each implementation slice. I verified the referenced review evidence. The private chat wording is attributed to the coordinator’s record.

One scope clarification for the build. Duet’s one loopback run with --leases on the standby proves the first promotion only. After promotion, snc_server.cpp:1910–1927 sets the new primary to NOT READY and gates readiness reporting on a nonempty witness list. Keep --witness on both members as specified in section 4 and LB-T4. Any relaxation should first demonstrate READY again after rejoin and a second failover. CI and Rust passed.
