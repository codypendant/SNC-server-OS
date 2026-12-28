# Rust stack 770-791 as merged (2026-12-28 04:51-04:53 UTC): do the merged heads carry Duet's approvals? (RUN, ~05:45 UTC)

Each PR's own lines at the approved head (diff from the PR below it at its approved head) were compared with its lines at the head
that merged (diff from main's squash of the PR below it): identical +/- lines for 771, 772, 773, 774, 775, 776, 777, 784, 791.
770 merged from 1c5c7f24, the head checked at 04:20 (slice identical to cfbb1d42's). So every Rust-stack merge carries an approval.

#801 at c4e7a1de (queue, READ): its records of Duet's verdicts match our files: 794 HOLD at ce6e25c6, 796 APPROVE f7598461,
793 joined hold then approved at 15263da1, the stack APPROVE by rule 7. APPROVE.
#799's documented limit is the witnesses' save time (a majority must save within about 300 ms), not AFR-R-63's 8 MiB answer bound.
