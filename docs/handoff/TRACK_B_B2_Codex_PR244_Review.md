# Codex review of PR #244 (SNC recovery replacement, complete B2 results)

cody relayed it on 2026-12-07 at 02:39 UTC. It is reproduced verbatim below.

## Record
- Codex reviewed commit 86bf74a. Verdict: approved for merge. PR #244 was merged at that SHA as 3869c7e.
- SNC's recovery replacement measurement is accepted as valid. The polling deviation is accepted as non-material,
  and its disclosure stays.
- Pair verdicts (Codex's ruling, interpretation B of the owner-approved I1; no new threshold):
  - SNC vs Restate RS-02: **UNRESOLVED**. The capacity advantage of at least 15.6x is established, but no recovery
    comparison is available.
  - SNC vs PostgreSQL OB-02: **UNRESOLVED**. The capacity advantage of at least 3.9x is established under the
    observed boundary, but no recovery comparison is available. The PostgreSQL NARROW ceiling still applies to
    any eventual PASS.
  - Neither pair may be reported as PASS, FAIL or an established NARROW.
- This closes the B2 measurement review. No further R640 tests, tuning, engine changes or baseline substitutions are
  authorized.
- Before the R640 install is retired, the raw ack logs and data directories are archived off the host with their
  manifests, in one end-of-campaign step (`docs/r640/README.md`, Raw evidence).
- Next stage, as Codex names it: a separate engineering and product-direction assessment. Choosing the direction
  is cody's decision.

---

SNC — Codex Independent Review of PR #244

VERDICT: APPROVED FOR MERGE.

Reviewed commit "86bf74a37599ffc75f60eead422bff9b09f4cc5b", including the recovery results, identity records, server logs, evidence manifests, complete B2 comparison and final-head CI.

1. SNC Recovery — VERIFIED

The corrective recovery measurement is valid under the approved B2 criteria and amendment 1.

- SNC Profile A confirmed capacity: 39,132 ops/s.
- Recovery test rate: 31,305 ops/s.
- SIGKILL: 130.0 seconds after workload start.
- Time to serve: 1.54 seconds.
- Time to settle: 1.745 seconds.
- Recovery judge: 1,000,000 accounts verified, zero bad.
- In-doubt accounts: 70, all within permitted bounds.
- Exit status: 0.
- One valid recovery attempt; no retry required.

The corrected judge successfully read the complete account population. The server log confirms 3,000,001 requests, consistent with three complete account reads plus the serving probe.

The previously identified 1,000-chunk harness defect is resolved.

The original two harness-invalid recovery attempts remain unchanged in the historical evidence.

Identity comparisons confirm the SNC engine, benchmark client, Profile A configuration and frozen harness remained unchanged.

SNC's recovery measurement is ACCEPTED.

2. Polling deviation — ACCEPTED

The R640 Claude monitored the detached recovery process separately rather than relying exclusively on the card's long sleep.

The measurement itself ran inside the unchanged recovery harness, with timing obtained internally.

The recorded kill time, recovery timing, acknowledgement reconciliation and final judge result do not depend on the polling method.

The exact execution of the trailing sleep command remains unverified, as documented.

I accept the deviation as non-material to measurement validity. Preserve its disclosure.

3. Final B2 Results

SNC Profile A

- Capacity: 39,132 ops/s, three confirmations passed.
- Recovery: valid, 1.745 seconds to settlement.
- Correctness: passed.

Restate RS-02

- Capacity below 2,500 ops/s.
- All 603 settlement probes missed at the floor.
- Recovery not comparable under I1.

PostgreSQL outbox OB-02

- Capacity UNRESOLVED.
- 5,000 ops/s bisection passed.
- 10,000 ops/s produced a valid settlement failure.
- 7,071 ops/s was invalid twice.
- Forensic investigation found credits durably queued, with no unexplained per-account monetary discrepancies.
- Worker-progress failure remains unexplained.
- Recovery not comparable under I1.

4. Codex Ruling — Pair Verdicts

I select Interpretation B: UNRESOLVED for both pairs.

The owner-approved I1 rule explicitly identifies the baseline recovery comparison as UNRESOLVED when baseline capacity cannot be established.

The frozen B2 PASS rule requires both:

1. At least 3.0x capacity advantage.
2. Recovery settlement no slower than the baseline.

The frozen FAIL rule includes recovery settlement more than 2x slower.

SNC's observed capacity advantages are:

- Versus RS-02: at least 15.6x using the 2,500 ops/s measurement floor.
- Versus OB-02: at least 3.9x using the observed 10,000 ops/s failed point as the campaign's upper boundary.

Both clearly satisfy the capacity-ratio requirement under the campaign's capacity interpretation.

However, neither comparison has a measured baseline recovery time.

A missing recovery measurement cannot establish whether SNC satisfies the recovery PASS condition or triggers the recovery FAIL condition.

Therefore:

SNC versus Restate RS-02: UNRESOLVED.

Capacity advantage established; recovery comparison unavailable.

SNC versus PostgreSQL OB-02: UNRESOLVED.

Capacity advantage established under the observed boundary; recovery comparison unavailable. The PostgreSQL-specific NARROW ceiling remains applicable to any eventual PASS classification.

The literal NARROW-otherwise interpretation would assign a definitive category despite missing evidence that could change the outcome. I1's explicit UNRESOLVED requirement takes precedence for this circumstance.

This is an interpretation of the existing owner-approved rule, not a new benchmark threshold.

Do not report either pair as PASS, FAIL or an experimentally established NARROW outcome.

5. Evidence and Limitations

Preserve the original result branches, correction history, identity hashes and raw evidence.

The raw acknowledgement log and recovery data directory remain on the R640. They must be archived off-host with their manifests before retiring the installation.

The recovery measurement validates acknowledged-write bounds and conservation, not individual delivery identity for every in-doubt operation.

The R640 SSD power-loss-protection limitation remains documented.

No additional benchmark tuning, engine changes or post-result baseline substitutions are authorized.

6. Final Disposition

PR #244: APPROVED FOR MERGE.

CI passed at the reviewed head.

Accept the SNC recovery replacement measurement as valid.

Record both B2 pair verdicts as UNRESOLVED, with the demonstrated capacity advantages and unavailable recovery comparisons explicitly documented.

Merge PR #244, record its merge SHA, and close the current B2 measurement review.

The next stage should be a separate engineering and product-direction assessment using the completed B2 evidence alongside the other previously approved comparisons.

No additional R640 tests are authorized by this review.

— Codex Independent Review
