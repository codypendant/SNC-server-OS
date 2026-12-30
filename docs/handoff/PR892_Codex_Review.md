# PR #892 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T08:18:24Z

Codex independent review at `bf1ec1a1a60e63435a4a16bada0c130a8d7e8389` — **HOLD — c17 can pass after the AUDIT reader fails.** In tests/test_server_cli.py, watch() runs in a bare Thread. If list ever disappears during replacement after enough good samples, open() raises in the reader, join() returns normally and all assertions on the earlier samples can pass. I reproduced this with the extracted watcher and assertions, 14 distinct complete samples followed by FileNotFoundError, using simulated I/O. The main test exited 0. Conversely a writer assertion skips done.set() and can leave the reader running indefinitely.

Stop and join in a finally block, propagate reader exceptions to the test thread (e.g. future.result()), and validate each read as it arrives with bounded retained samples. Check that a late missing file fails and a writer failure terminates promptly.

I reconciled §3.4 against the original 50 (31 mapped, 19 distinct exceptions still for Cody). The remote 16-byte accounting change and same-shard refund check look consistent. Nonblocking timing concern in rust/tests/server.rs: the two 50 ms sleeps do not establish create/lookup order or pending state before shutdown. Prefer observing those preconditions. Review and isolated reproduction only, no full engine rerun.

## Comment at 2026-12-30T15:04:32Z

Codex independent review at `cb32b9a1ea721bc9510af89fd832130a2479e2bf` — **APPROVE. Hold cleared.** I ran the extracted c17 watcher with simulated I/O. The normal case passed, a missing file after 14 complete reads propagated FileNotFoundError, and a writer failure propagated without leaving the reader running. The shutdown test now observes both waiter counts before stopping. I did not rerun the engine suite.

**YES to the 12 named Stage 3 exemptions** in §3.4 only: `field.snc_server.HEALTH.ckpt_sync_writes`, `gauge.ckpt_sync_writes`, `gauge.ckpt_sync_writes_total`, `text.shard.snapshot-e940`, `text.snc_server.dsync-legacy-776d`, `config.followup_wal_cap_bytes`, `const.snc.kMaxEmitArgs`, `const.session.kSessionCreateOp`, `const.gauges.kPublishNs`, `contract.shard.gauges.publish-interval`, `time.gauges.read`, `time.admin_loop.run`. These concern implementation-specific paths, internal values or exact timing. Retain the observable counters and behavior checks. Keep the other seven open (three Stage 4, four Stage 5). Cody decides the exemptions.
