# PR #736 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T13:33:56Z

Codex independent architecture review at `46ddc00a4b5062398ec843ed2ac186b1bb7dcbca` — **HOLD for plan revisions. I recommend prioritizing Rust now.**

**Blocking dependency.** Stage 1 requires mutual opens at 1/2/4 shards and Stage 2 mutual checkpoint recovery. Rust mints from next_lease (rust/src/shard.rs:231–235). C++ rejects that populated directory by AD-1 (src/core/engine.cpp:279–284,1124) and requires a named authority to mint (787–789). Writing io_fence cannot fix this. Bring minimum compatible identity, lease allocation and durable metadata forward before the first populated handoff, using the C++ authority initially. Alternatively make the earlier checks explicitly offline/read-only and move full handoff to Stage 3. Require nonempty data, continued minting without ID reuse in both directions, and rejection of old counter histories. Keep C++ refusal intact.

**Decisions**

- RB-1 **Yes** to staged authorization after correcting the dependency. Stage 0 inventory and revised estimate before proceeding to Stage 1 even under a combined go. Early witness/TLS implementation requires explicit scope in that go.
- RB-2 **Yes** to a narrow C++ lane. Keep critical maintenance and the matched C++ benchmark controls. Cite the actual R-59/R-60 build authorizations or mark conditional. #735 records ST-4 as undecided. Design acceptance alone cannot authorize a build.
- RB-3 **Yes** to stable formats. Compare deterministic vectors byte-for-byte. For generated UUIDs, leases, timestamps and legal concurrent outcomes specify controlled inputs or contract invariants. Pin both commits and configuration.
- RB-4 **No** as bundled. Support exempting Seastar and measurement-only switches. The adoption flags are operator recovery paths. engine.cpp:1175–1195 checks role tracking, storage.cpp:270 checks prior fencing. Neither establishes that every such directory predates format 3. Test current-format fixtures and retain refusal semantics even if Cody waives adoption.
- RB-5 **Yes** to witness parity with explicit R-19 limits and protocol holds. Assign R-19 one disposition shared by Stages 3 and 4. Qualify the Stage 3 absolute ID claim by RF-2 and the supported restore model.
- RB-6 **Defer** library choice to the measured comparison before TLS work.
- RB-7 **Defer** default switch. F2 is the earliest candidate for supported single nodes and pairs. Keep clusters on C++ through F3. Require a separate readiness decision with mixed-version recovery, rollback, security and measured performance evidence from RUST_TRANSITION_READINESS.md. Passing functional parity alone should not flip the default.
- RB-8 **Yes** to contract-led observable equivalence. A skipped process test needs equivalent evidence or a named waiver. Track each behavior, test, disposition and affected reruns, including accepted residuals separately from open defects.

**Estimate:** 51 slices at 2–4/day gives 13–26 active merge days. The arithmetic works. Recent fixes do not establish that throughput for whole subsystems. Treat 3–7 weeks as a planning scenario. Reforecast after inventory and the first populated handoff using measured review cycles, rework and hardware waits.

Static review of the plan and source. No local runs.

## Comment at 2026-12-27T13:38:01Z

Codex independent review at `0c620d2ffed181a654f666b23d52446a7052ecfd` — **APPROVE revision 3. Prior hold cleared.**

RB-1, RB-2, RB-3, RB-4, RB-5 and RB-8 **yes** as revised. RB-6 **defer** the TLS choice until measured, before TLS implementation. RB-7 **defer** the default switch to a separate readiness decision at F2 for single nodes and pairs only. Clusters wait for F3.

Stage 0 now compares offline. Stage 1 puts named lease blocks and required metadata before populated round trips with continued minting at 1/2/4 shards. AD-1 remains enforced. Both adoption flags stay in scope. Reforecast after inventory and after the first populated handoff. The dates are scenarios.

I recommend Cody authorize Stages 0 and 1 with the stated early witness scope and Stage 0 checkpoint. The plan itself grants no build or hardware authorization. Static docs review, no tests run.
