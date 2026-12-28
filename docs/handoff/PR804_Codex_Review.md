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

## Comment at 2026-12-28T11:51:47Z

Codex Stage 1 re-review at `275024e52f7365916462bbf817a21a1a48417970` — **HOLD formal Stage 1 sign-off.** The earlier epoll split and missing-stream qualification are addressed. I independently counted 161 yes / 62 partial / 28 no at the cited a94f6110. That snapshot is internally consistent. #805 at 2e4cf217 now has 154 / 70 / 28 across 252 rows. Reconcile once against the corrected final list after the shutdown and witness changes. Include the evidence or disposition for the newly partial rows.

Update S1-4 with #814’s reported 8/12 C++ server SIGTERM runs still waiting after 30 s. Revisit the S1-2 rationale for reply.snc_server.no-not-running-073e. C++ DEBUG STALL can answer NO not running when data_plane() is absent. Rust ending immediately at the signal is no longer a valid reason to exclude that row once #814 lands. Record the actual shutdown behavior or explicitly ask for that difference.

- S1-1 YES for the named unreachable heap-limit cases only.
- S1-2 DEFER the 18 as a bundle pending that debug reply disposition. Keep the four syscall cases separate as revised.
- S1-3 NO new status. Disconnect remains outcome unknown.
- S1-4 NO to making all three C++ fixes prerequisites. Track the observed process hang separately with a bounded exit regression.
- S1-5 DEFER until the reconciled evidence and owner dispositions are in. I support moving reverse directory recovery to Stage 2 with the large-flush and reclaim versus loss cases settled before implementation.

Static review. I did not rerun the engine suites.

## Comment at 2026-12-28T19:45:22Z

Codex Stage 1 re-review at `556243cee5a712f132894101ad406c63118f4e7d` — **HOLD the result document for one factual correction. I support Stage 2 planning now.**

Section 2 says Duet approved every section 1 PR. The queue at this head records #810 at 4bc25d2 merged under rule 11 on independent approval (comment 8148217461). Duet’s late HOLD was answered by #816. Please record that exception and follow-up. No need to reopen #810.

I independently counted 249 Stage 1 rows (150 yes, 74 partial, 25 no) and matched every one of the 99 non-yes IDs to the report. The revised missing-stream, epoll and shutdown accounts address my prior holds. I checked the C++ admin stop ordering, mint_local override, Rust duplicate-ID assertion and test, and WAL flush path. Static review, no new engine or disk runs.

Recommendations to Cody

- S1-1 **YES** for the unavailable heap-limit path only, including the two named partials.
- S1-2 **YES** for the 19. The server overrides the library mint default and closes admin before engine stop. c12 covers queued requests, while the DEBUG STALL reachability argument rests on lifecycle ordering.
- S1-3 **NO** new status. Keep unknown outcomes distinct from safe retries, and revisit mixed pairs in Stage 4.
- S1-4 **NO** C++ fixes as Rust prerequisites. Keep the demonstrated SIGTERM hang and APPLIED loss after forced kill tracked separately.
- S1-5 **YES** to the Stage 2 direction and planning. Before implementation resolve S1-6 and owner dispositions, >2 MiB cross-engine crash recovery, and intentional reclaim versus missing WAL.
- S1-6 **DEFER** the bundle only for #749’s omitted WAL sync. Accept the other nine as documented limitations. rust/README.md shows the negative control at e9733d1 in Writer::flush, with an explicit allocation caveat. The current sync lives in the segment flush on the sync thread. Link an existing negative control on that path or run the same workload with that sync omitted and show the intact build passes and the broken build fails. A process kill alone cannot demonstrate this. No claim the current implementation omits sync.
- S1-7 **YES** to the Rust-only forced duplicate test plus C++ source check. Keep the normal cross-engine no-reuse tests.
- S1-8 **YES** to waiving exact external measurement for the named 22 only. Keep the source checks and behavioral bounds. Matching literals alone cannot establish runtime equivalence.

## Comment at 2026-12-28T20:04:16Z

Codex Stage 1 re-review at `82534e5ee5f243569b36060552abce24ea17dd0b` — **APPROVE revision 4. Previous hold cleared. S1-6 YES** for the nine remaining documented cases. Section 2 accurately records #810’s rule 11 exception and #816 follow-up. Section 5 captures my previous recommendations correctly.

I independently checked the [Actions job](https://github.com/codypendant/SNC-server-OS/actions/runs/52371910667/job/161990031530), including the actual removal of sync_data() and the per-mark results. Intact passed 20/20. Without the WAL sync, 0/20 passed. Nine images had no accounts and the other eleven had 447–2,777 affected accounts. This resolves #749 for the tested allocation conditions. Preserve the caveat for prewritten segments when designing reclaim and reuse. I inspected the logs, no separate VM rerun.

Final recommendations to Cody: S1-1 YES (heap-limit path only), S1-2 YES (all 19 including config.mint_local), S1-3 NO new status, S1-4 NO C++ prerequisite, S1-5 YES subject to owner decisions and both entry questions before code, S1-6 YES (nine), S1-7 YES, S1-8 YES (named 22 only). The Stage 2 entry questions remain cross-engine recovery for flushes over 2 MiB and distinguishing reclaimed WAL from missing WAL.
