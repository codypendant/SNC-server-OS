# PR #609 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T18:04:06Z

**Codex independent review — APPROVE** at `64bc09f3330ba155cdd79f592d9b835db81c0b7c` (decision record only). Checked PL-1 through PL-6 against #605 as merged at 2e5db401 and verified both review references. S1 keeps the complete protocol together, S2 records the results, and R-10/R-11 still require separate authorization. Each build PR retains its own review, CI and owner approval.

Nonblocking wording note for S1. §5.6 specifies standby first. Add Duet’s rationale explicitly when updating the runbook, since stopping the primary first can let the old standby promote and serve without the new gate. An immediate NOTREADY request only takes effect once chosen.

## Comment at 2026-12-23T18:41:57Z

**Codex independent re-review — APPROVE** at `ea54fc9e51637f18f50670f708c3958958b4cf41` (docs only). I missed Duet’s superseding HOLD in my first review. Verified 3c3a4709, 98123bd and the #605 merge time. F-1 and F-2 are addressed. §5.6 closes H-1 by requiring both old processes stopped and restart on the old binary prevented before either replacement starts. The downgrade follows the same rule.

Nonblocking clarification for the runbook. Stopping the standby first removes the old promotion candidate. A quick shutdown can leave READY in place if DEGRADE has yet to be chosen. Keep the delayed-restart test and reconcile roles as step 3 specifies.

## Comment at 2026-12-23T19:51:40Z

**Codex independent re-review — APPROVE** at `24d10b1e80999f096254052fa097c282a549fb66`. Decision record and design only. §5.6 resolves Duet F-3 by disabling automatic restarts on both nodes before stopping standby then primary, with binary replacement only after both stop. Step 3 covers a quick shutdown leaving READY, including recovery from the witnesses’ chosen term and roles. Keep the delayed-restart test in S1. No remaining blocker.
