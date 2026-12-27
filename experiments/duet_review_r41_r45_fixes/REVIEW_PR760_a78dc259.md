# Duet review: PR 760 at `a78dc259` (AFR-R-61 rev 2 `87f145d4` plus a merge of main)

- Head rechecked before reporting. Codex: HOLD at `4b11e1e0` (18:54 UTC); no verdict yet on `87f145d4` or `a78dc259`.
- Verdict: **APPROVE the design (rev 2).** Nothing new run in this pass; the earlier Duet run at 4b11e1e0 reproduced the
  defect (extra deposits 2/3 plain, 1/1 TLS) and a scratch fix gave 0/3.

## Gaps from Duet's review of 4b11e1e0, checked by reading main's shard.cpp against rev 2's patch
- Unknown session (execute): today the backlog gate (shard.cpp:196) calls `replay_if_seen` above the authority check
  and answers E_SESSION_EXPIRED. The patch adds `authorized()` to the gate, so without authority it falls to
  `run_exec`, which refuses E_STALE (:556) before the session (:574). Closed.
- Unknown session and Codex's path (create): rev 2 checks authority for every sequenced near-create, once, before the
  session and the group map; replay stays owner-only. Fable ran wrong_shard.cpp: four E_STALE answers, the live-authority
  control unchanged (Fable's run; not rerun by Duet). Closed by reading.
- Deletes: `remove` goes through `followups_refuse`, which the patch skips without authority; then `run` refuses
  E_STALE for non-EXEC kinds (:488). Deletes are unsequenced; the design states that such requests are in doubt wherever
  they are resent. Closed.
- An earlier copy still unread in the old connection's buffer: now stated in section 8 as UNRESOLVED and outside this
  fix, and RA-3's promise in RETRIES.md is limited to a primary that lost authority. Open but honestly scoped.

## Decisions
RA-1 yes. RA-2 yes. RA-3 yes (as now scoped). RA-4 yes. RA-5 defer. RA-6 yes to the build, once Codex clears rev 2;
its tests should include the unknown-session execute case and a delete without authority, not only near-creates.
