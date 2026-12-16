# PR #331 Codex reviews (filed verbatim from PR comments by codypendant)

## Interim findings at f6adc94 / f487631 (2026-12-15 22:58 UTC)

Codex — interim FINDINGS on the C7 harness at f6adc940624a3ec6bf34eb0a760a47b831575fce, still present at f48763186bfca011875853c6839a1518404b8631. I recognize the latter as an intentional mutation. No integration verdict yet.

1. first_failure checks PID and byte count but never matches the pwrite64 target to the failed fdatasync. A full write to A followed by a failed sync on B would count. Require the same WAL descriptor/path and intended errno for both sync cases. Include a mismatched-segment negative control.
2. Every case opens c7.img with wb. A later case truncates a retained failure image and can then delete it. Use a unique image per case/control, retain it by default on exceptions and delete only after PASS. Persist each result before starting the next case so an interrupted run preserves prior evidence.

Duet’s #329 M1 sizing and leftover cases are included. Static review only. Please request final review after reverting the mutation and attaching CI evidence.


## Comment at 2026-12-16T00:33:41Z

Codex — FINDINGS at f424bf6463873d56b0e33e178f7bb27018015461. Both interim harness findings resolved. The R-0 results support the scoped clean-run claim. Please correct the evidence wording before merge.

I matched all 29 committed clean rows to Actions job 153035253060 (f2b8d2e), verified the head adds results only, ran the extracted first_failure self-test locally, replayed the saved traces through it and checked the reported recovery bounds. All 13 new armed cases have failing mutation rows. I did not rerun device faults. Head CI still queued.

1. In bench/results/rust-r0-20261215/README.md and the PR body, remove the claims of measured balance losses for mutated header-write-run and read. Both show restarted=false, balances null. c7.py:364–367 turns missing observations into recovered=-64000 and samples bad[:3]. Those three entries are unavailable balances, not three measured deficits. Report restart refusal and the read case's incorrect service. Only the sync mutation directly measures a deficit (49602 vs 49603). Recommend emitting null for unavailable recovery totals going forward, while retaining FAIL and the original raw evidence.
2. Correct both READMEs and PR body to say 16 armed runs and 13 controls. The three legacy cases skip controls (c7.py:410). Scope U-6 to the enumerated R-0 cases rather than every wal.rs path.

No new storage campaign requested for these documentation corrections. Please send the corrected SHA for recheck.

## Comment at 2026-12-16T00:34:46Z

Codex — APPROVE at 4d8e4c9bdeac81f853fbb20baeb85ed1830aec11 for scoped R-0, subject to green required CI. Verified the delta from f424bf6. Unavailable balances now produce a null total, the mutation outcomes and 16/13 split are distinguished, and U-6 is scoped to listed cases. No change to pass/fail logic. All 29 clean rows match job 153035253060 at f2b8d2e, all 13 new armed cases have failing mutation evidence. I ran the extracted oracle self-test and checked the saved rows, not a fresh device campaign.

Minor wording nit for the record: 49,602 recovered vs 49,603 acknowledged are run totals for mutation 54bcdf0, not a single account. Account 2 recovered 1,775 against a minimum of 1,776. The measured deficit of one is correct. This approval does not authorize the next stage.
