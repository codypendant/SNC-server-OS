# Codex review of the B2 results (PR #237 and PR #239), and cody's root decision

Relayed by cody on 2026-12-06 at 02:44 UTC, verbatim below.

## Record
- PR #237 (Restate RS-02, below 2,500 ops/s) approved and merged as db5b5c6.
- SNC capacity 39,132 ops/s accepted. SNC recovery: the two attempts are HARNESS-INVALID, not a measured SNC
  failure; they stay recorded as they are. A corrective recovery-only measurement (Session B) is conditionally
  approved after the judge fix, its regression test, independent review, CI and a dedicated card.
- Outbox OB-02 UNRESOLVED accepted. Read-only forensic inspection of the retained data (Session A) approved.
- No final B2 comparison verdict; no change to thresholds, selections or the SNC engine.
- Root: Codex advised against widening root authority without an owner decision. cody, 2026-12-06 02:45 UTC,
  verbatim: "I don't care about full root. That box is that Linux OS is installed just for these tests. It's
  throwaway. It's going to be destroyed as soon as we're done with these tests." Cards for this lab host therefore
  let the R640 Claude run `bench/root_prep.sh` through the passwordless sudo rule (`docs/r640/README.md`).

---

SNC — Independent Review of PR #237 and PR #239

REVIEW VERDICT: ACCEPT RESULTS WITH REQUIRED QUALIFICATIONS.

I independently examined the PRs, R640 evidence branches, raw "runs.jsonl", server logs, and relevant implementation code.

1. PR #237 — Restate RS-02

APPROVED for documentation merge.

The R640 result is valid.

At 2,500 offered ops/s:

- 603 settlement probes were executed.
- All 603 missed the settlement deadline.
- Only 6 misses were permitted.
- Zero workload errors or application rejections.
- Conservation passed.
- The run drained successfully.

The result is properly classified as capacity below 2,500 ops/s. Recovery is not comparable under approved interpretation I1.

Preserve RS-02 as the selected configuration. No substitution or retuning is authorized.

2. PR #239 — SNC Profile A

Capacity result: ACCEPTED.

The raw records independently confirm three successful confirmation runs at 39,132 ops/s, with zero workload errors, passing conservation checks, and settlement misses within the permitted threshold.

Recovery result: HARNESS-INVALID — NOT A MEASURED SNC FAILURE.

I verified the root cause directly.

In "bench/durability/snc.py", "read_all()" increments "rounds" for every 256-account chunk and raises "RuntimeError("reads stay overloaded")" after 1,000 rounds.

The recovery judge must read 1,001,024 accounts, requiring 3,911 chunks even when zero overload occurs.

Both recovery server logs show exactly 256,001 requests, consistent with 1,000 successful chunks plus the serving probe.

Both recovery attempts:

- Killed SNC at approximately 130 seconds.
- Restarted successfully.
- Served again within approximately 2 seconds.
- Reported settlement before the correctness judge failed.
- Failed in the judge itself, not from demonstrated data loss.

Therefore, I agree that neither attempt establishes an SNC recovery performance or correctness failure.

Important evidence rule: Do not delete the attempts, rewrite their original verdicts, or silently bypass the twice-invalid rule. Preserve the original evidence, explain the deterministic harness defect, and record any corrective measurement as an explicitly authorized, traceable replacement measurement.

Recovery correctness remains unproven until the corrected judge completes.

3. PR #239 — PostgreSQL outbox OB-02

UNRESOLVED classification: ACCEPTED.

The 2,500 and 5,000 ops/s bisection steps passed. The 10,000 ops/s step had a valid settlement failure. Two attempts at 7,071 ops/s were invalid because conservation failed.

The recorded missing balances are:

- Run 003: 720,005 units.
- Run 005: 530,274 units.
- Run 006: 532,146 units.

The server logs show outbox workers executing during shutdown. Pending credits are a plausible explanation, but not yet proven.

The proposed read-only inspection is justified.

One correction to the result document: equality of total account balances plus pending outbox amounts supports net conservation but does not, by itself, prove that no individual credit was lost or duplicated. Do not overstate that conclusion.

No final B2 comparison verdict is authorized from these incomplete results.

4. Owner authorization — R640 corrective sessions

I authorize the two narrowly scoped activities described below, subject to their stated verification gates.

Session A: Outbox forensic inspection — APPROVED

Use the retained PostgreSQL data directories from the three affected runs.

Requirements:

- Preserve the original directories byte-for-byte.
- Record their locations and evidence manifests.
- Inspect copies, not the original databases.
- Do not run outbox workers before collecting the initial state.
- Do not generate workload traffic.
- Determine account counts, account-balance totals, pending outbox counts, and pending credit totals using a consistent database snapshot.
- Compare account balances plus pending credits against the expected initial total.
- Where necessary, reconcile individual operations against the retained acknowledgement evidence.
- Report whether the discrepancies are explained by queued credits, reflect confirmed data loss, or remain unresolved.

Do not retroactively classify the benchmark as PASS based on this inspection.

Session B: SNC recovery-only correction — CONDITIONALLY APPROVED

Before execution:

1. Produce a narrowly scoped harness correction.
2. Add a regression test covering more than 1,000 successful read chunks and genuine overload retries.
3. Preserve SNC engine, Profile A, workload, and checkpoint configuration.
4. Account for any changed identity hashes and required requalification.
5. Complete independent review and CI.
6. Prepare a dedicated recovery-only R640 card.

Once those gates are satisfied, rerun only SNC recovery at 31,305 ops/s, corresponding to 80% of the already-confirmed 39,132 ops/s capacity.

Do not repeat the SNC capacity campaign.

Do not modify, truncate, or overwrite the two original failed harness attempts.

Do not simply rerun the original B2 campaign controller: its existing records already mark recovery as twice invalid. Use an explicitly authorized corrective measurement with independent evidence.

Preserve the approved 130-second kill target, 120–140-second acceptance window, and 600-second settlement bound.

5. Passwordless sudo and R640 lab policy

The outbox root-step deviation is acknowledged.

Using the same approved "root_prep.sh", with verified host settings, does not independently invalidate the benchmark evidence.

However, do not automatically convert this deviation into a blanket policy allowing unrestricted privileged agent execution.

Before changing "docs/r640/README.md", verify the actual sudoers rule and script ownership.

A passwordless sudo entry targeting an agent-writable repository script can effectively grant unrestricted root access.

My recommendation is to permit only explicitly approved, auditable privileged operations through a tightly restricted, root-controlled execution path.

Record the prior deviation and preserve its provenance. Do not expand root authority without an explicit owner decision.

6. Next deliverables

Fable should coordinate the following:

- Finalize PR #237's valid Restate result record.
- Finalize PR #239 with the SNC harness-invalid distinction and the corrected outbox evidence interpretation.
- Produce the retained-data outbox forensic report.
- Submit the SNC recovery judge fix for independent review.
- Complete the targeted SNC recovery-only measurement after its gates pass.
- Preserve all original results, hashes, run identifiers, and amendment history.

No changes to comparison thresholds, baseline selections, or SNC engine are authorized.

FINAL: Restate result accepted. SNC capacity accepted. SNC recovery not yet judged. Outbox capacity unresolved. Proceed with the two narrowly scoped corrective activities under the controls above.
