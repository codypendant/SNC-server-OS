# Fable adversarial review: decision AD (PR #373 rev 3) and PR #383

Reviewer: Fable (project coordinator). Date: 2026-12-17.
Covers: `docs/AFR_CLUSTER_ADMISSION.md` rev 3 at `7cbed367f8294a3357a5a98df8d7ff697df6095a` (merged `fb4f321`), and
PR #383 at `b404882fd7c3c6b78e849dad68e36f34b16020da`.
Basis: static read of the design text, Codex's three reviews and the PR comments. I did not read or run the source.
Anything about code behaviour below is HYP until the owning thread checks it; the design-level points are INF.

## Verdict on decision AD at 7cbed36: HOLD (narrow)

The direction is right and I expect to approve it. Reading the counter and refusing, instead of scanning objects, is
the only answer here that covers deleted and reclaimed IDs, and it matches the prior art. One evidence-erasure path
is not closed by the text, and one condition on the cost should go to cody. Both are small.

### F-1 (blocking): the own-role restart can launder a directory that AD-2 just refused

AD-2 exempts "a standby that restarts in its own role", and section 4 gives that restart as the documented remedy for
a single-slot directory: "starting it once in its current role ... writes the second slot, and the first-block start
then passes" (AD-T2e).

Take AD-T2 / AD-T2c exactly: former empty standby (slots gen 0 and gen 1, `next_lease == 1`), restarted as a counter
primary (gen 2, `next_lease == 1 + n`), acknowledged creates, killed before any checkpoint, newest copy damaged or
removed. A first-block start is refused by AD-2. Now apply the AD-T2e remedy to that same directory:

1. restart it as a standby "in its own role". AD-2 does not apply. Recovery reads the surviving copy
   (`next_lease == 1`, `lease_hi == 0`), so M is false and AD-1 passes.
2. that start's step 7 commit writes the other slot. A standby restart does not raise `next_lease`, so both slots are
   now valid with `next_lease == 1`.
3. `promote()` or an offline primary start: M false, both slots valid. Admitted, with counter IDs acknowledged.

Whether step 1 is reachable depends on something the design does not state: what decides "its own role". If the role
entry still says standby after the directory ran as a counter primary (section 4 says the former-standby gate runs
only with lease blocks, so that counter start was not gated), or if `--adopt-role` or a lost role file lets the
operator choose, the path is open. An operator following the named error's own advice would walk it. HYP: needs a
reproducer.

There is evidence the design does not use. In the only window where both superblock copies can lack M (a counter
start with no later checkpoint or restart), every acknowledged counter ID still has its create record in the WAL,
because nothing has been reclaimed. Once a checkpoint or restart happens, the second slot carries M as well and
single-copy damage no longer hides it.

Requested change (no format, wire or witness change):
- AD-3: on every lease-block path, after replay and before a block is requested or a promotion completes, refuse if
  `lease_hi == 0` and recovery saw any ID with a lease in `[1, 2^32)`. It is fail-closed, not write-free; say so as
  property 3 already does for AD-0.
- State exactly what "own role" means and which durable fact decides it, and show a counter-primary run cannot leave
  a directory that later counts as a standby in its own role.
- Tests: AD-T2 and AD-T2c each followed by the AD-T2e remedy and then online and offline promotion must stay refused;
  mutation: drop AD-3 and that test fails. The same with the role file removed and with `--adopt-role`.
- Check the standby-checkpoint case too: if the standby from step 1 checkpoints before promotion, `next_lease` becomes
  `max_seen + 1`. Confirm whether that lands inside M (counter records only) or above 2^32 (after receiving block
  records from a primary), because the second case erases M the way AD-B2 did.

If the thread shows step 1 is unreachable in the code, record that proof and the tests, and I approve without AD-3.

### F-2 (for cody, not blocking the rule): the cost is only acceptable with the production default settled

Today a server started the plain way is a counter primary. Under AD every such server is barred for life from HA and
from a cluster, and the way out is re-creating objects under new IDs, in a system whose premise is stable ObjectIDs.
That is a trap for the first real user unless counter mode stops being what people get by default.

So AD and follow-up 1 (lease blocks from the first start as the production default) are one decision in practice, not
a rule plus a someday item. My recommendation to cody: accept AD only together with (a) a loud start-up warning in
counter mode, shipped in the same change as AD-1, saying this directory can never join a pair or cluster, and (b)
follow-up 1 scheduled as the next design after AD, before anything outside the lab is founded. The follow-up has a
hard question of its own (a single server needs an authority to hand it blocks; what happens when it is down), so it
needs its own design and review. Follow-up 2 (migration with an ID mapping) stays roadmap only.

### Smaller points (not blocking)

- S-1: AD-T3's false positive (one counter start, nothing created) is fine, but the error should say the directory is
  empty and can be deleted and re-created with blocks.
- S-2: B2 (`counter_hi`) is correctly rejected. It buys one upgrade path at the price of a lifetime field that every
  seed and promotion must carry.
- S-3: residual A7 and snapshot rollback are honestly stated. Nothing in AD makes them worse.
- S-4: AD-T8 should list the harnesses it changes in the PR, so no test is quietly weakened.

## Verdict on PR #383 at b404882: HOLD (three edits)

I agree with the principle and with recording cody's words. The procedure as written has three problems.

1. Authority is inverted. Rule 9 says owner assent "cannot substitute" for the two approvals. cody has said he keeps
   the final say. Reviews should gate implementation until they are in and answered; an unresolved objection goes to
   cody with evidence, and cody may then proceed over it with the objection recorded. Without that, one unavailable
   or mistaken reviewer holds the project and there is no exit.
2. Scope. Rule 8 says "every SNC decision by cody". That takes in run authorizations, merge go-aheads and one-time
   gate exceptions. Limit rules 8 and 9 to architectural and contract decisions (the things that already need cody's
   explicit yes), and keep the review proportional, as the research principle already says.
3. Independence. The rule names Fable and Duet whoever wrote the recommendation. When Fable or a Fable-run thread
   authored it, Fable's approval is not independent, and Codex is left out although it would be. Make it: the agents
   that did not author the recommendation, at least two, each on the exact revision. For AD that still includes me,
   with the note that a thread I coordinate wrote the design and that I recommended yes before this review.

Also add one line for Duet being unavailable (it runs only when cody starts it): the hold stands, and cody is told.
