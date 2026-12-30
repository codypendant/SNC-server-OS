# Duet reviews, 2026-12-30 ~15:10 UTC (READ, short)
Missed again: Codex HELD #892 at bf1ec1a1 (08:18:24 UTC) and #890 at 7be0027d (08:18:39 UTC), about a minute after
Duet's check at 08:17:16. #892: c17's AUDIT reader ran in a bare thread, so a reader that failed after enough good samples
let the test pass, and a writer failure could leave the reader running. #890: A2 claimed every acknowledged write is in
the standby's log (true only for two-copy OKs), and the witness model let READY on record imply current possession after
a standby restart. Duet saw neither.
#892 at cb32b9a1: APPROVE. The reader is a future, stopped and joined in finally, its exception fails the test, each read
checked on arrival, at most 301 kept; the two 50 ms sleeps replaced by waits on GAUGES waiters. The 12 rows: YES to
exempt (3 ckpt_sync_writes, snapshot, dsync-legacy, followup_wal_cap_bytes, kMaxEmitArgs, kSessionCreateOp, three gauge
timing rows, admin_loop.run). One check for Fable (INFERRED): kSessionCreateOp is op 1 of the session type ("never run
by clients"); confirm a client's EXEC or CREATE naming op 1 on a session is refused alike by both servers.
#890 at b14b8459: S4-1 YES (A2 split into two-copy and one-copy OKs; witness model with per-shard, per-term proof lost on
restart, after=N, and the promotion check), S4-3 YES, S4-4 YES. Duet's S4-2 note is now in the rule.
#893 at c3c1519d (test_io_fence timing): APPROVE. t0 before the release timer starts, full 500 ms; T2 proves the summed
bound by refused - released < 1000 after join (an early refusal underflows and fails, as it should).
