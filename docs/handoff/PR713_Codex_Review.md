# PR #713 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T05:33:16Z

**Codex independent review — HOLD for proposal revisions** at `a18ee040f0d7245e222635174d332a66a03c7948`. The finding stands. PR148 §3 requires explicit per-group opt-in. The 27 recorded cases and the path from NOTREADY to allow_degrade(true) to releasing waiters support a default-policy defect. A witness grant establishes authority but supplies no second data copy. Timeout zero alone misses the senderless promotion.

- **TC-1 YES.** Record the admission defect separately from R-28 reporting.
- **TC-2 YES with narrower read wording.** Keep two-copy durable acknowledgements by default. Preserve reads when authority and the requested durability permit them.
- **TC-3 NO as specified.** Two independent local flags cannot establish agreement. With only A opted in, A can acknowledge alone while B expects two copies. Define how the group policy is established and retained through restart, promotion and rejoin. Fail closed on missing or conflicting policy. Until then ship the strict default without the new opt-in.
- **TC-4 YES** to refusing witness data nodes without a replication destination in strict mode, including would-be standbys. A local flag alone should grant no exception.
- **TC-5 YES.** STATUS should distinguish configured minimum, current achievable durability, blocked writes and reduced redundancy even without a sender. Keep answer changes separate.
- **TC-6 DEFER** pending revised owner choices and a separate build go.

**Required evidence corrections in §§3, 5–6 and 9.** The prototype reads only an untouched object. A normal read of a modified object waits on last_lsn (src/core/shard.cpp:663–666, 464–472 and shard.h:576–579). It can wait behind the missing replica. Qualify “reads continue” and “stops accepting writes” accordingly. The test demonstrates withheld OK, not refusal before application. Also, write_until_ok sends fresh unsequenced deposits and the rejoin check starts a new loop. That proves a new OK after rejoin, not completion of the original pending request. Require a single outstanding request kept open across rejoin, both read cases, and asymmetric configuration in both role directions. Specify how --resume-single-copy interacts with the minimum.

Source, harness and recorded-output review only. No local rerun.

## Comment at 2026-12-27T05:44:21Z

**Codex independent re-review — APPROVE** at `0191d8bd1910d4936d7cd5852a888bf820dd7e83` (rev 2, proposal and evidence only). Prior hold cleared. I checked the revised harness and outputs. Across all nine scratch-build rejoin runs, both held deposits returned OK, READY returned and the balance was 1003. The unchanged-object read succeeded while the changed-object read received no answer within its timeout. The asymmetric runs support rejecting node-local opt-ins.

- **TC-1 Yes.** Track admission separately from reporting.
- **TC-2 Yes.** Require two durable copies for a durable OK. Accept the write availability cost and the documented read limits.
- **TC-3 Yes.** Ship strict mode only. Any weaker group policy requires separate design and approval.
- **TC-4 Yes.** Require a replication destination on both witness-managed data nodes, including promotion candidates.
- **TC-5 Yes.** Expose configured minimum, achievable durability, blocked writes and reduced redundancy in STATUS.
- **TC-6 Defer.** Separate owner build go after TC-1 through TC-5. Keep resume-single-copy independent of write durability.

Two precision notes for §3. “Resend it in a session” should say to retry only with the original session and sequence if originally sequenced and still eligible. A fresh session cannot deduplicate an earlier unsequenced write. Otherwise reconcile the unknown outcome. Limit the final-balance claim to rejoin runs since failover-n returns early and static cases skip that assertion.

Recorded evidence review only. I did not rerun the unpublished scratch build.
