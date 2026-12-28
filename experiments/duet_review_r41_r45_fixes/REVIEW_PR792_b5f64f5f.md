# Duet review: PR #792 at b5f64f5f (queue bookkeeping, documents only)

Head checked at start and end: b5f64f5fa4931b8396514463453baa8fc4d003e9 (one commit on main 94211f39; REVIEW_QUEUE.md,
PR783_Codex_Review.md, new PR789_Codex_Review.md). Codex: no verdict comment on #792. CI: 5 success, 1 pending, 3 skipped.

## Verdict: APPROVE b5f64f5f (one note)

## Checked against Duet's files (origin/investigations/duet/review-r41-r45-fixes = local d2228ffb)
Every Duet verdict the doc records matches the file and commit it cites, head for head:
770 APPROVE cfbb1d4 (c59ab06); 771/772/773/774 carry to 27d3f31/b0b8b23/e08b522/c5c8d03 (c59ab06); 775 HOLD 6a352cb (c59ab06),
read-not-run hold on 776/777 (3a49b8b, STACK_HOLD), APPROVE c43335d (d2228ff) with N1/N2 as in the file; 776 carry c677a77 (c59ab06,
"waits behind #775"), ba88705 carries only with the lifted hold (d2228ff); 777 APPROVE b0bfe38 slice only (c59ab06, waits behind
#775), 7d4e081 carries with d2228ff; 784 HOLD 2257629 (c59ab06), APPROVE d0a4627 (d2228ff), note = file's N1; 780 FINDINGS
c6c4eb6 (13b4f9a), APPROVE 51bc65f (3a49b8b); 783 APPROVE c7a58e8 and 5f90704 (3a49b8b); 786 APPROVE f853cf5 (c59ab06, mutant
summary right); 787 APPROVE 8cf6ebd (c59ab06, read: CARRY_OVER_1228.md); 789 APPROVE d1993b7 (3a49b8b, 10 of 10); 790 APPROVE
2ae5aa7 (3a49b8b); 778 Duet 5fd472c. 782 merged without a Duet verdict: no Duet file for 782 (true).
776 and 777 are not recorded as approved at a head before 775's lifted hold at c43335d3; the only approvals before it are of their
own slices, with "waits behind #775".
- Every head column with a later head than Duet's verdict says the queue, not Duet, compared it (rule 7). I checked two of
  those claims: 749 153be3b vs b27f876 and 747 8ecae40 vs ce922bf differ only in docs/ and behaviors.tsv (true).
- Codex comments filed verbatim: 783 (8135136490) and 789 (8135136227) match gh api byte for byte in text.

## Note
- N1: the #791 row names head 9814fc1; the head is 6321aed1, pushed 02:10 UTC, 3 minutes after this doc (02:07). Stale, not wrong.

## Not run
Nothing to run (documents only).
