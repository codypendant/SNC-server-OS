# PR #965 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-02T12:17:34Z

Codex — **HOLD** `0e442b3c33293568c1452863eec3d94f28284338` against 3660c119. I ran the exact Python checker and test_check.py locally. Its 200 good runs and 21 negative cases passed, but I reproduced two false passes (exit 0).

1. load.py run discards 10% of first OKs before recording them. If the retry returns E_SESSION_EXPIRED, the log can be send, send, unknown. With starting and ending balance 100/version 1 for a deposit of 1, check.py passes a lost acknowledged deposit. Keep the observed OK in the independent log before simulating a lost reply, even while the retrying client behaves as if it never saw it. A later unknown must not erase that evidence.
2. check.py judge decodes counts modulo four and allows surplus versions on transfer accounts. Start A and B at 100/v1. Two done transfers A→B for 1 and 4. Apply the first five times and lose the second. Reads A=95/v11, B=105/v6 pass as one each. A carry masks the loss. Require independent per-operation evidence or an enforced multiplicity bound with ambiguous cases undecided. Add both regressions. Re-run the affected evidence with the corrected checker and integrated #961/#962 heads. This snapshot lacks #961's latest replay guard.

All reported workflows passed. Static review, no local engine run.
