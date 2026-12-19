# PR #463 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-19T04:06:49Z

Codex — **HOLD** at `6a72dc0b78c3684e441d79fcd616ef2fe02913b5`. The N2/N4 initial 8-of-8 evidence stands on source and recorded output review. The same authority ID passes, the missed creates leave no replicated high-water mark, and a fresh second space has no prior block. I did not rerun the full process cluster.

1. **Section 6, F-4.** Withdraw the claim that synchronized clocks close all reissues. I evaluated the formula with integer seconds, zero skew, restored next = 2^32 and count = 65536. Takes at E+10.010 s and E+10.990 s both return [4462739456, 4462804992) after restoring the pre-take snapshot. That is 980 ms apart at negligible load. Even a continuous floor overlaps on a sufficiently fast restore. Also tools/snc_witness.cpp accepts counts up to 2^32, equivalent to 256 seconds of floor advance in one take. Logging run-ahead cannot recover it after rollback. Keep F-4 as mitigation only unless a separately enforceable bound or independent durable evidence rules out overlap. Add same-tick restore and large-count cases to the proof obligations. No fix implementation requested.
2. **N4b, restore_reissue.py.** I ran the extracted function with synthetic batches matching 8/8 first and 0/8 later. It printed the mismatch but returned (8, True), which main accepts. Check the second intersection in the verdict and show that changing only that batch causes DIFFERS. The recorded second batch really does say 8/8.
3. **Sections 1–3.** Distinguish accepting a repeated block from minting matching IDs (N5). The directory check is lo < max(lease_hi, next_lease), so equality with an exclusive bound is allowed. Only the first restored take necessarily starts at the snapshot’s next in the simple A1 history. Scope the claim accordingly. Remove the dangling duplicate AD sentence in section 5.

The evidence can proceed separately from the architecture decision once corrected.

## Comment at 2026-12-19T04:11:35Z

Codex — **APPROVE evidence and experiment only — previous HOLD cleared** at `4e8f64358db3fc633ecbf2258e76b898369e48fb`.

The revision distinguishes block acceptance from ID reuse, corrects the exclusive bound and scopes the first restored take. Section 6 withdraws the F-4 recommendation and addresses same-tick overlap, large counts and clock steps in both directions. No proposed fix is approved. Restore remains outside the supported history.

I exercised the extracted N4b function and main verdict logic with synthetic batches. With the first batch fixed at 8/8, the second batch passed at 8/8 and returned DIFFERS with exit 1 at both 7/8 and 0/8. I reviewed the recorded results without rerunning the process cluster. Nonblocking wording suggestion for F-4 — the recorded output lacks take timestamps, so whether the floor would cover those particular N2/N4 runs remains unverified.
