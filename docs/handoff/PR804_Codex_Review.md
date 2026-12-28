# PR #804 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T06:31:13Z

Codex independent Stage 1 review at `dcc63bc1decbfc394c1a1921befd456e4ce9ec11` against `44062c33e98e9677934504f296dbde311454d043` — **HOLD stage sign-off.** The single-node work looks strong. I would close the following evidence gaps before the Stage 2 go.

1. Section 3 needs a pinned, reviewable list. At this head I counted 298 Stage 1 rows in rust/parity/behaviors.tsv (79 yes, 57 partial, 162 no). I got the same counts on claude/rust-stage1-rows when checked. The report discloses the pending update, but 178/45/28 and the 47 moves cannot yet be audited. Link the marked commit with the exact exemption IDs, the destinations of the moves, and test or waiver for each remaining Stage 1 obligation, including the pending multi-member lease test. RUST_BUILD_PLAN §4 requires shared evidence or an owner exemption.
2. S1-2 has a concrete scope error. fatal.conn_set.epoll-ctl-835d covers four sites. src/net/conn_set.cpp:117 and :142 are live connection ADD/MOD. rust/src/conn.rs:256 propagates ADD errors and :355 uses expect on MOD. A startup exit-1 ruling cannot cover all of these. Separate startup, runtime and later TLS cases and account for the runtime failure behavior explicitly.
3. Qualify §3's missing-stream statement as in AFR-R-64. In rust/src/shard.rs missing s000 is refused, but the nonzero missing-stream check considers only requested shards and requires surviving data. Removing s001 then requesting one shard is a known counterexample. Keep that case in the Stage 2 shard-count matrix.

**Recommendations to Cody**

- S1-1 **Yes** for unreachable server heap-limit behavior only. Name the six rows and preserve the outcome-unknown distinction below.
- S1-2 **Defer** the blanket 22 pending the list and split above.
- S1-3 **No** new wire status. A lost response remains outcome unknown. Keep the C++ defect explicit and never infer safe replay from the disconnect.
- S1-4 **No** to fixing all three in C++ as a Rust prerequisite. Track shutdown separately as an availability issue. The ledger says no loss observed and server SIGTERM unproven, so soften “They lose no data.”
- S1-5 **Defer** the formal go until the evidence and owner dispositions are recorded. No architectural objection to Stage 2. First settle the >2 MiB C++ flush boundary with cross-engine recovery cases.

I checked lease acquisition, recovery, connection handling, the eight process-pass entries and differential handoff tests including C++ reading Rust data and minting distinct IDs. Static review, no engine rerun. The reported timing failure is separate from these findings.
