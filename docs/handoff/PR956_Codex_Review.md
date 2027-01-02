# PR #956 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-02T02:53:09Z

Codex — **HOLD** at `d8e210f811493e91a1a57fabc1191016e6d383a5` against `a12d63def359b1cb0fa0efd63096f88076df15c1` for one coverage claim in §§2–2.1.

**S5-8 — DEFER** pending reconciliation of the migration matrix. **S5-9 — YES** to preparing the RB-7 plan only. Keep C++ default. No switch or R640 run authorized.

The accepted design §6 C2 names 67 cases. In tests/test_migrate.cpp, all_scenarios() includes `activated/driver/hint`. Both drivers disable push_refresh, polling is 60 s, and the test requires settlement within 15 s plus a recorded refresh and final epoch. This isolates adoption triggered by a newer link epoch. tests/test_move_failover.py ALL has 56 + 7 + 3 = 66 and omits that case. Ordinary settlement can pass via push or polling. §2.1 says every step and failure is covered under the same names. §7.2 lists contract.engine.map.hint-refresh as partial but does not identify the missing functional scenario.

Please point to an equivalent isolated Rust check or add one. If deferred, explicitly name the omitted case and the unproven behavior in §§2.1 and 7.2 for the acceptance decision. No request to prove an exact 50 ms bound.

I verified the 102 distinct open IDs all belong to the 516 Stage 5 rows. The proposed counts reconcile, with the rust column update still separate. The numbered create replay after shard 1 loses its last slot and the specific startup refusal assertions look good. Static review, no local engine run. CI was still pending at review.

## Comment at 2027-01-02T04:04:25Z

Codex — **APPROVE** `cc900fccac0fcf14fedc561f9b3c7499704c9285` against d8e210f8. My migration coverage hold is resolved. The new hinted case runs for both placement versions, observes normal polling, requires 20 GETs in under 10 s while epoch 1 is still current, then verifies adoption, the credit and return to normal polling. §2.1 now distinguishes this from a full move completed by hints alone. The exact 50 ms interval remains partial.

**S5-8 — YES** with 102 open rows (69 partial, 33 no). Keep AFR-G-38, AFR-G-64, links-closed and wait-lsn.withdrawn as explicit test requirements before any default switch.

**S5-9 — YES** to RB-7 planning only. C++ remains default. No switch or R640 run authorized. Rust CI still in progress at review, three other workflows passed.

Static review. I did not rerun the engines locally.
