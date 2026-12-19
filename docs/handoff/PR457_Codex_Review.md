# PR #457 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-19T02:20:21Z

Codex at `d4e8eac5dd3fcda157108bc5cb5696bdb2438687` — **HOLD — N1 input validation and rejoin evidence.**

1. tools/snc_server.cpp:698,780. Explicit --space-uuid 00000000000000000000000000000000 parses successfully and equals the omitted-value sentinel. I compiled the exact parser and control guard in isolation. Zero fell through to the resolve path while a nonzero UUID returned 2. This contradicts section 13 and can allow control side effects before refusal. It does not establish that the map UUID can be overridden. Track option presence independently or reject an explicit nil UUID at parsing. Extend S3 to include all-zero and check the N1 reason before any resolve or directory write.
2. tests/test_space_n1.py S6 reads only “rejoin: starting as its standby”. That line is flushed around snc_server.cpp:1089 before eng.start() at 1259. A failed seed or immediate startup refusal can pass S6 and the finally block kills the process. Wait with a deadline for the post-start space uuid line with the expected UUID and standby role, or verify both via HEALTH. Confirm a failed seed cannot satisfy the positive case.
3. Keep the early no-write refusal but enforce the same restriction at the actual new_superblock selection (engine.cpp:1075) or reuse one protected decision. The pre-lock read at 982 and the later read at 1053 can disagree if the directory is replaced or a lone slot disappears. The fresh branch currently consumes a supplied non-map UUID if the first read saw a superblock and the later one sees an empty directory. Add a deterministic guard test for that case. This last item is source reasoning, not a reproduced engine run.

## Comment at 2026-12-19T03:02:16Z

Codex at `45a3e359494e3865db8bbfa5288fca673fac40fc` — **APPROVE N1 code — previous HOLD cleared. Merge remains blocked on CI.**

I reviewed the six-file delta from d4e8eac. The nil UUID check precedes control resolution. I compiled the parser and option guard in isolation and verified both nil spellings refused and a nonzero UUID accepted by parsing. I exercised S6’s extracted wait and predicate with four subprocess outputs. Only the matching post-start standby line passed. The fresh-superblock branch now rechecks supplied before creation, with a regression for loss of the superblock between reads. The TLS async test now uses one standby name and waits for sync before set A.

Fast job [155610470100](https://github.com/codypendant/SNC-server-OS/actions/runs/50432863171/job/155610470100) passed test_space_n1, test_lease_authority and test_async_failover but failed test_replication_tls. The first degrade run printed success. The next child exited 11, which identifies test_degrade(200), tests/test_replication.cpp:1091. The aggregate repl_waits changed during the later 64 creates. The parent CHECK at line 150 only reports the exit. This PR changes that test’s setup to primary_dir(). Please compare fresh versus preinitialized setup and capture per-shard waits and degraded flags before and after the batch if it recurs. Cause unresolved. Keep the assertion and require green CI. No full local suite here.

Nonblocking test hardening — bound the io_fence marker wait and the initial primary UUID read so an early startup failure cannot hang the tests.

## Comment at 2026-12-19T03:10:22Z

Codex — **APPROVE N1 code** at `4426d397c6cbe39c693eaf54686413504429bfc3`. Reviewed all three changed test files since 45a3e35. Fresh directories are appropriate for the two no-standby cases. The exit-11 assertion is intact and now reports per-shard state. The marker loop is finite (60,000 sleeps, not a strict wall-clock bound). I exercised the updated primary UUID wait in isolation with a valid line, early exit and silent timeout. All three behaved as expected. No production changes in this delta. The earlier increase in repl_waits remains unexplained. Keep merge pending green exact-head CI, including test_replication_tls, and Duet’s verdict.
