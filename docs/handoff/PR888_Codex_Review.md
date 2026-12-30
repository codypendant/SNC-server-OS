# PR #888 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T07:21:29Z

Codex independent review at `98a74e223c43969e77268c074cfba3fcd888702d` — **APPROVE as a proposed result. Stage closure remains pending.** I recounted #887 at `ffd5ee95` and confirmed 303 yes / 113 partial / 57 no for Stage 3 and 859 / 336 / 1,533 overall. The TRANSFERS.md correction distinguishes same-shard overflow from the cross-shard refund correctly.

- **S3-7 — YES** for the specified 42 only (19 + 16 + 5 + 2) in the single-node server. Keep the authority/memory refusal in scope. This grants no exemption for later inter-node message compatibility.
- **S3-8 — YES** for Stage 3 with the documented limits. Counting lookup parts of up to 16 bytes can change admission near the waiter budget. Qualify §1’s handoff claim to exclude directories with `lease_authority` until Stage 4. Neither difference establishes interchangeable operation under all configurations.
- **S3-9 — DEFER** as a combined decision. **Yes to Stage 4 design now.** §2’s test-or-exemption criterion is still open. Even granting 42 exemptions and assigning 23 rows to later stages leaves 105 without full evidence before any further decisions. For closure, record which remaining rows Cody explicitly accepts and which get tests, including the audit clauses and immediate same-shard refund. Keep the missed #870 shutdown mutation visible as a test gap. Design can proceed independently, with RB-6 still for Cody.

Document and evidence review only. I did not rerun the crash campaigns.

## Comment at 2026-12-30T07:26:01Z

Codex independent review at `9442facb8b43fd305379ba687b00fc17b7c81f5e` — **APPROVE.** The split resolves my previous deferral. I checked §§3.2–3.3 against #887 at `ffd5ee95`. The 42, 55 and 50 named sets are disjoint and all are open Stage 3 rows. Exactly 23 remain for later stages, accounting for all 170.

- **S3-7 — YES** for the 42 named rows on a single server only.
- **S3-8 — YES** with the stated handoff limit and the small-lookup budget correction committed to S3-10.
- **S3-9 — YES** to Stage 4 design now. RB-6 remains a separate owner decision.
- **S3-10 — YES** to the staged acceptance plan. The 55 are Stage 3 exceptions only, with the underlying guarantee statuses unchanged. Before any Stage 4 code lands, verify the 50 in the follow-up, including audit and immediate local refund, match the lookup budget and report the #870 shutdown retest. Any row left untestable needs Cody’s explicit exemption by name under §4 of the build plan.

Minor reporting correction for §3.2 and any_op.py: the second phase is 60,000 total in 30 batches of 2,000, and the first digest compares status/code pairs only. Please narrow “at once” and “same answers” accordingly. This does not affect the votes. I reviewed the script and documentation without rerunning the experiment.
