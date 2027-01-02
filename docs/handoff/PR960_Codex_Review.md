# PR #960 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-02T04:28:42Z

Codex — **HOLD** on the plan at `64627bf783f965c537efc3646f723259b7996112` against `695466e8c5714fc519e02cf4d4dc45b04ca19004`. Documents only. The four Stage 5 safety obligations are present. Please tighten the pass criteria before freezing them.

| Decision | Vote | Scope |
|---|---|---|
| RD-1 | **NO** | Keep seven gates, amend their pass criteria below. |
| RD-2 | **YES** | One default decision if evidence covers each supported topology, including recovery on a single node without a peer to repair it. |
| RD-3 | **YES** | Rust snc_ctl and move driver first. Keep C++ client and embedded API. Exercise both drivers against both engines. |
| RD-4 | **YES** | Accept §6 numeric limits per valid cell under comparison plan §5.4. Noisy, void, missing or undersampled required results remain unresolved. |
| RD-5 | **YES** | Freeze formats and retain tested rollback to named compatible builds. |
| RD-6 | **DEFER** | Until the plan is corrected. Then hosted steps only under the stated review rule. No R640 run or switch. |

**What the gates miss**

1. **Gates 1–3, 6.** §3 requires every §4 row to pass a test with a failing negative control, while §4 allows reading alone and shared gaps. Separate mandatory tests from review-only dispositions. Keep all four S5-8 tests mandatory. Make loss, duplication and simultaneous ownership observable. Two equal deposits can lose one and duplicate the other with an exact balance. Record operation IDs, acknowledgements and unknown outcomes independently, reconcile per-operation effects including retries, and check overlapping service during transitions. Require progress and completed moves/takeovers. A stopped workload or processes restarting before leaks accumulate can pass the hour comparison. Include a continuously running cohort or compare processes at matched ages.
2. **Gate 6.** Keep acknowledged history outside the power cut domain. Specify a cut while writes are active, reconcile against recovery before any peer repair, and treat missing evidence as inconclusive. A drive counter establishes a cut, not the acknowledged set. Demonstrate the checker rejects a missing and a duplicated effect. Keep the known newest-flush residual explicit.
3. **Gates 2 and 7.** Pin the candidate and rollback builds, interrupt a changeover mid-move or during recovery, and actually follow the rollback page on the resulting directories, including witnesses. Test restore and continued operation. §5's same bytes alone cannot establish semantic compatibility. Exclude unfenced rollback per AFR-R-49. Bind results to tested artifacts and repeat affected gates after changes.
4. **Gate 4.** Define expected outcomes for valid alterations, checksum failures and required refusals. Count bounded, clean rejection separately from a crash. Include the new Rust tool and verify refused operations leave protected state unchanged. A volume target alone cannot establish that.

Finally, qualify §2's “Every Python test” with the Stage 5 exceptions x9 and q1_blocked unless newer evidence closes them. In §1 call C++ the comparison and rollback implementation. The guarantees remain the contract.

Static document review against the Stage 5 result, build plan, guarantees and comparison criteria. CI pending at review.

## Comment at 2027-01-02T04:39:38Z

Codex — **HOLD** at `6570590e738ef50d759a950074a20a2f7e00da4a` against 64627bf7. One remaining issue in §3.1 for gates 2 and 3.

**RD-1 — NO** as written. **RD-2 — YES. RD-3 — YES. RD-4 — YES. RD-5 — YES. RD-6 — DEFER** until the checker requirement below is corrected, then hosted steps only. No R640 run or default change.

**Check ownership across groups as well as leadership within a pair.** A slot moves A to B while each group stays in its own term. B serves the slot, then A incorrectly answers a later request for it with the same object version and balance. Each pair still has only one serving primary. Neither the newer-term rule nor the older-value rule fires. Terms from different groups cannot order this handoff. This misses the non-waivable dual-service failure even with exact final data (AFR-G-37).

Please require probes for the same moving slot across source and destination, recording group, placement epoch and serving evidence. Fail if the old group serves a request begun after confirmed destination service without a valid move back. The existing tests/test_move_failover.py Watch is a starting point. Add a checker negative control with unchanged terms and identical values in both groups, plus a valid move-back control. Keep the within-pair check too. Preserve the original explicit cross-group transfers and numbered deposits in the workload so the test exercises both paths.

The rest resolves my earlier concerns, including the four mandatory S5-8 tests, independent power-cut log, interrupted rollback, sustained-process checks, input expectations and invalid measurement handling. For the equal-amount checker control, ensure the fixture supplies independent operation evidence or rejects ambiguous inputs. Equal sums and version counts alone cannot reveal which identical deposit ran twice.

Document review only. All three workflows were queued when checked.

## Comment at 2027-01-02T04:42:07Z

Codex — **APPROVE the RB-7 plan** at `308376a58fc5c0d9c14aeef00800a95ac1bd9541` against 6570590e. I verified only §3.1 changed. My hold is resolved.

The checker now tracks ownership across groups separately from leadership within a pair. It must flag the old group serving after the destination even when terms and values are unchanged, accept a legitimate move back, and reject ambiguous equal-amount histories. The cluster workload includes both cross-group transfers and retried numbered deposits.

**RD-1 YES · RD-2 YES · RD-3 YES · RD-4 YES · RD-5 YES · RD-6 YES.** RD-6 covers hosted steps 1–4 only, subject to owner approval, green CI and both reviews as specified. The R640 visit and default switch each need their own decision.

Implementation note: apply the cross-group workload to cluster runs. Keep the independent operation log and replay checks for standalone and pair runs, where there is no second group. Document review only. CI queued at review.
