# Post-B1 C++ integration plan

**Status: order ACCEPTED by Codex (2026-12-13); may start.** cody approved B1 closure on 2026-12-13 01:29:39 UTC
(`TRACK_B_B1_Closure_Owner_Decision.md`), which lifted the C++ benchmark pin. Each PR is integrated by the thread that
owns it, one at a time, under the gates below. Codex's final assessment (2026-12-12) sets the priority: correctness
closure, not another performance campaign; no optimization or scope expansion.

## 1. Order
One PR at a time onto the real integration head (main after the previous merge):

| Step | PR | Subject | Head when written | Known state |
|---|---|---|---|---|
| 1 | #266 | AFR-R-33: group-aware catch-up, durable history ID, protocol versioning, reseeding | b91cb28 | Codex conditional approve at 79f1d34 (2026-12-12), held for B1; focused re-review at b91cb28 pending |
| 2 | #268 | U-7 in C++: post-lookup replies wait for what they observed; admission before lookup | a368689 | Codex HOLD at f0e9f76 (differential CI after #264, E_FENCED LOCAL/REMOTE regression); re-review state to check before step 2 |
| 3 | #267 | AFR-R-34 M1 in C++: non-OK creates answer the null ObjectID | e7637c6 | Codex HOLD at c84619c (forwarded E_FENCED test); depends on Rust M1 #265 (merged); re-review state to check before step 3 |
| 4 | #269 | AFR-R-34 L1: mint only from fresh lease blocks; lease-authority identity | 68b9ec2 | Codex HOLD at 2e31f69 (L1-C cluster-wide identity); focused re-review at 68b9ec2 pending |

Each PR enters its step only with Codex's approval at the head being integrated.

Why this order:
- #266 first: the highest-priority demonstrated integrity defect (Codex), and the largest change; later PRs rebase
  onto its recovery and catch-up code rather than the reverse.
- #268 before #267: both change reply and completion paths in `Shard`; U-7 sets when a reply may be released, and M1
  only changes the ID a non-OK create carries, so M1 is the smaller rebase onto U-7. INF: if #268's re-review runs
  long, #267 can go first; the two are independent in intent, and the conflict is textual.
- #269 last: its rule (a replicated node without lease blocks is refused at start) breaks the replicated-setup tests
  of #266 and #267 until they are given lease blocks (FACT, reported in #266's trial integration). Merging it last
  puts that test change in one rebase, #269's, instead of in every earlier PR.

## 2. Gates for each step (all at the resulting commit)
1. Rebase or merge onto the actual integration head; no force-push on shared branches.
2. Resolve cross-PR interactions explicitly, and list them in the PR.
3. Correctness regressions for the defect, each shown to fail with the fix removed (mutation tests).
4. Three-way verification: author plus two independent reviewers briefed to break it. Same-model subagents are
   reported as such, not as independent review.
5. Durability (`dm-log-writes`), replication, recovery and sanitizer (ASan/UBSan, TSan) suites.
6. CI green at that exact commit, including the Rust differential test.
7. Any failure is fixed before the next PR starts. Green CI on separate branches is not evidence that the combination
   is correct.

## 3. Interactions and follow-ups to carry
- #269 ↔ #266, #267: lease blocks in replicated test setups (above).
- #269 requires `--lease-authority HEX` on every node of a static multi-group configuration (`--cluster` with more
  than one group); without it the node is refused at start. Under `--control` every group takes blocks from the
  control quorum. A single-group cluster or replicated pair may omit it. `bench/lab/lab.py` multi-group (Profile B)
  command lines must gain `--lease-authority HEX` once #269 is in, as a separate reviewed change (lab guard).
- #268 ↔ Rust: verify the C++ refusal semantics against the accepted Rust behavior (#264) in the differential test.
- AFR-D-02 stays open after #266 (Codex).
- Permanent ObjectID uniqueness across startup, promotion, deletion, rollback, migration and supported failover
  histories is the acceptance bar for #267 and #269 together, not for either alone.
- The Rust implementation continues only under separately authorized research slices.
