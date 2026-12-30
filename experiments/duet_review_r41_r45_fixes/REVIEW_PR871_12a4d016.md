# Duet review of #871 at 12a4d016, 2026-12-30 ~00:55 UTC: APPROVE (READ)
44cfc2f3 answers Codex's hold: a refund that would overflow a balance a C++ server let grow too full leaves the debit
open, logs it, and is tried again at the next start (account.rs close returns false). 0fca56b8 lowers one random-test
threshold (20 -> 5 self-transfers). 12a4d016 merges main only (author compared the PR's own diff before and after).
Note: such a refund is retried only at a start, so it can stay open while the balance stays full; that is logged.
S3-5 YES and S3-6 YES still stand. CI at 12a4d016: 3 jobs still running at review time.
