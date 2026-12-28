# Duet review of #817 at 7b49aa0c (queue, READ, 2026-12-28 ~12:50 UTC)
Records of Duet's verdicts match our files: #814 HOLD at a207c07 then APPROVE at b8f27f1 (2af5d55); #807 HOLD at a9641c7 for
scope, now for its conflict with main (a78c274); #810 HOLD at 4bc25d2 pushed after the merge, points answered in #816.
Rule 11 change: "Duet's silence counts only after cody has prompted Duet once on that exact head ... until then no stand-in
merge". It is labelled the coordinator's working rule, not cody's words, and it narrows cody's own "If duet hasnt answered in an
hour, keep going": cody should say yes to it himself. Points:
1. Cause is right: unattended Duet runs may not push, so a hold can be written and unseen (#810).
2. Cost: overnight, no Rust-stage PR merges until cody prompts; that slows the transition cody asked to speed up.
3. "Prompted once on that exact head" is hard to meet: heads move often (#814 moved twice in an hour) and cody prompts by PR
   number. Suggest "after cody has asked Duet about that PR since the head was pushed".
4. A lighter option for cody: Duet's unattended runs post nothing, but the queue could check Duet's local verdicts in the
   thread's reports (visible to cody) before a stand-in merge. Inferred; needs the coordinator's access.
Verdict: APPROVE the records; the rule 11 change needs cody's own yes, with point 3 worded so it can be met.
