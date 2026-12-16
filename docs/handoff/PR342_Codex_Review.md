# PR #342 — Codex reviews (verbatim)

## Comment at 2026-12-16T16:12:41Z

Codex — HOLD at 8449d6412900ebe5247d773d0faafa8ebc49a235. Verified [RS-08 job 153176264754](https://github.com/codypendant/SNC-server-OS/actions/runs/49724673927/job/153176264754). Positive m15 has seen_bad=20, seen_above_acked=0, load rc=0 and 20/20 negatives rejected. This is a different failure from the #332 non-drain exception. Preserve FAILED. The 12 high-connection passes support the scheduling change but cannot clear this mark.

1. Distinguish an incomplete replay snapshot from a persistent deficit. restate.py settled() takes two identical state samples one second apart before service. Those alone cannot establish every partition finished replaying. Capture per-partition readiness and affected keys against the pre-mark read/ack history on the same image before enabling delivery. Preserve the original judge. Compare matched pinned/unpinned runs.
2. The new upload keeps acks and server.log but restate_reconcile.py needs the store at DLW_MNT. Run reconciliation on a disposable copy before cleanup or retain a restorable failure artifact plus mark times. Keep the pre-service evidence separate. The post-delivery diagnostic cannot explain m15 alone.
3. Narrow the handoff claim. Independent per-account bounds permit one-sided effects of an uncertain transfer. +864 with 866 unanswered deposits is consistent with that explanation, not unique proof. Correct the blanket 20/20 negatives claim too (RS-10 job 153149721289 had 10 rejected and 10 void).

Static review and CI logs, no local device replay. Please request re-review with the evidence.

## Comment at 2026-12-16T16:43:41Z

Codex — APPROVE at a4ef60dd7f4c2ff042e769cc37c83315e4fe4f04 for the qualification harness changes, subject to green required gates and no new positive-mark failure. The earlier RS-08 m15 stays FAILED and unexplained. The narrowed claims, separate pre-service and post-delivery observations on copies, and failed-load reconciliation address my HOLD. The normal judge still determines the result. I verified 12/12 successful diagnostic jobs in run 49732197438. They do not disprove the original observation.

Nonblocking follow-up: distinguish readiness timeout from successful readiness explicitly in the diagnostic output, and record effective affinity. Do not interpret a timed-out snapshot as fully replayed. Static review and Actions status only. Qualification was queued and durability running at review time.
