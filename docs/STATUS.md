# Prototype status

What the code covers today, measured against the
[SNC v0.1 Object & Execution Specification](https://claude.ai/code/artifact/8a25e96e-09ae-43ef-9e42-d6763e1eebd9)
and the handoff's development sequence (§24).

## Rust-native core, slice 1 (2026-12-10, PROPOSED)

cody's "Go." (2026-12-10, `docs/handoff/RUST_Slice1_Owner_Decision.md`) lifted the build pause and the ADR's timing
clause for one slice: `rust/` holds a ground-up Rust shard (ObjectID ownership, execute, WAL with acknowledgement after
durability, crash recovery), tested against the C++ engine by a differential test and by crash, torn-write and
corruption tests (`rust/README.md`). The WAL bytes both engines use are written down in `docs/WAL_FORMAT_V1.md`. No
contract changes; the C++ engine stays the reference. B1 ran on it and closed on 2026-12-13
([closure record](handoff/TRACK_B_B1_Closure_Record.md)).

Slice 2 (cody 2026-12-10 04:13 UTC, "continue with the Rust"): `snc_rs_server` serves the shard on wire protocol v0.
On a GitHub-hosted VM, dm-log-writes kept every acknowledged write at 20 of 20 marks and the negative control rejected
20 of 20 (U-2, loop device, not hardware power loss). Real write errors (EROFS after an I/O error, ENOSPC, rollover
ENOSPC) stop the server per C7 and lose nothing acknowledged (U-6, partly; gaps in `rust/README.md`). Exploratory (not counted)
measurements vs the C++ engine on two VMs: `bench/results/rust-slice2-20261210/`. Further Rust slices wait for the
Rust/C++ comparison plan and cody's authorization (2026-12-10 05:22 UTC directive).

**2026-12-27:** [RUST_BUILD_PLAN.md](RUST_BUILD_PLAN.md) is accepted
([owner decision](handoff/RUST_Build_Owner_Decision.md)): Rust must match current C++ in every way, in stages with exit
criteria. Stage 0 is under way. Rust now refuses an unknown name in its WAL instead of starting empty, and does not serve
a directory with state it would ignore.
Every Rust ObjectID now comes from a lease block of the C++ witness, and C++ can go on from a Rust directory.
One pinned thread now serves every Rust client without blocking on any (D-8), with C++'s output bounds.
It goes on working while a second thread syncs the WAL, with C++'s group-commit rule.

## Next milestone: experimental validation / falsification

**Experimental Validation / Falsification Milestone: planned after S1 and
the required correctness fixes** ([EXPERIMENTAL_VALIDATION.md](EXPERIMENTAL_VALIDATION.md)).
Decided by cody on 2026-11-04.

- **Scope freeze after S1.** No major platform expansion until the
  milestone's GO / REFINE / NARROW / STOP decision. That covers native
  Documents, generic Events/Timers, WaitSets, Activation, the Agent
  Runtime, an MMO framework, a plugin platform, security/capabilities,
  multi-tenancy, a Rust rewrite, and DPDK/VPP.
- **Exceptions:** work a validation workload explicitly requires, and
  fixes for defects that would invalidate an experiment (R08, R11 are
  candidates).
- **Order:**
  1. S1 (approved, PR #44).
  2. The baseline readiness review
     ([EXPERIMENTAL_BASELINE.md](EXPERIMENTAL_BASELINE.md)): approved
     with corrections (PR #45).
  3. The pre-baseline tests and any blocker fixes they force: done and
     approved (PRs #47 to #53); the correctness gate is clear.
  4. **Now: campaign preparation** ([CAMPAIGN_PREP.md](CAMPAIGN_PREP.md)).
     The SNC-only R640 pilot (CP-1A) ran on 2026-11-06 and aborted under
     its rule (no stable peak). Step 1 found a benchmark defect (the ids file on the
     data SSD), fixed by scratch isolation (approved). The corrected proof passed and the
     causal cells show the unpaced checkpoint is the refusal source (accepted:
     engine design gap). The checkpoint/backpressure design
     ([CHECKPOINT_BACKPRESSURE_DESIGN.md](CHECKPOINT_BACKPRESSURE_DESIGN.md))
     was accepted as direction (PR #67) and its revision 2 approved (PR #68).
     S0 observability (published gauges, no behaviour change) was approved
     in architecture and scope (PR #69). S0.1 (seqlock memory order) was
     approved (PR #70), so S0 is complete. The two known HA test-harness
     races were fixed (PR #71, approved). S1 resource-specific admission
     ([S1_ADMISSION.md](S1_ADMISSION.md), PR #72) was not approved as
     complete ([handoff/PR72_S1_Review.txt](handoff/PR72_S1_Review.txt));
     the S1.1 corrections ([S1_1_CORRECTIONS.md](S1_1_CORRECTIONS.md),
     PR #73) resolved its blockers but left replay waiters outside the
     budget ([handoff/PR73_S11_Review.txt](handoff/PR73_S11_Review.txt));
     S1.2 ([S1_2_REPLAY.md](S1_2_REPLAY.md), PR #74) closed it and was
     approved, so S1 is complete
     ([handoff/PR74_S12_Review.txt](handoff/PR74_S12_Review.txt)). S2, the
     paced checkpoint walk ([S2_PACING.md](S2_PACING.md), PR #75), was
     approved and is complete
     ([handoff/PR75_S2_Review.txt](handoff/PR75_S2_Review.txt)). S3-D
     ([S3D_WRITEBACK.md](S3D_WRITEBACK.md), PR #76) chose C3 and was
     approved with conditions
     ([handoff/PR76_S3D_Review.txt](handoff/PR76_S3D_Review.txt)). S3, the
     bounded writeback ([S3_WRITEBACK.md](S3_WRITEBACK.md), PR #77), had
     its core approved ([handoff/PR77_S3_Review.txt](handoff/PR77_S3_Review.txt)).
     S3.1, the engine lifecycle fix for teardown with checkpoint I/O in
     flight (section 10 there, PR #78), was approved
     ([handoff/PR78_S31_Review.txt](handoff/PR78_S31_Review.txt)). S3.2,
     one lifecycle gate over every shard-submitting Engine method
     ([ENGINE_LIFECYCLE.md](ENGINE_LIFECYCLE.md), PR #79), and S3.3, the
     data-plane lease and promote/checkpoint serialization (sections 9-11
     there, PR #80), were approved, and S3 is complete
     ([handoff/PR80_S33_Review_S4_Authorization.txt](handoff/PR80_S33_Review_S4_Authorization.txt)).
     S4, the staggered final sync with K node tokens
     ([S4_SYNC_TOKENS.md](S4_SYNC_TOKENS.md), PR #81), had its core
     approved ([handoff/PR81_S4_Review.txt](handoff/PR81_S4_Review.txt));
     K is a hypothesis, default 0 (unlimited). S4.1 (PR #82: admin replies
     sent whole or cut visibly; the fairness wording) approved, and **S4 is
     COMPLETE** ([handoff/PR82_S41_Review.txt](handoff/PR82_S41_Review.txt)).
     Required before S6: follow-up intake backpressure (S1.1 section 3).
     Its design only is authorized:
     [FOLLOWUP_INTAKE_DESIGN.md](FOLLOWUP_INTAKE_DESIGN.md) (option D,
     credit-bounded destination staging) was approved as the base
     architecture in cody's review (handoff/PR83_Design_Review.txt), with R1
     rejected. As ordered, the `WalStream` active-buffer u32 overflow is
     fixed first (PR #84: checked growth, 1 GiB maximum, fail-stop;
     bench/results/walcap-validation-devvm-20261109). Rev2 of the design
     (reply-only follow-ups and enforced `max_emits`, an exchange budget X
     that makes B2 structural intra-node, cross-node end frames as D.2) is
     approved with conditions (handoff/PR85_Design_Review.txt); rev2.1 adds
     them (per-invocation emit reservation, coalesced paged resume), and
     D.1 (intra-node) was authorized. D.1 is implemented (PR #87): its core
     is APPROVED and its completion was held on a closure PR
     (handoff/PR87_D1_Review.txt). **The closure PR (witness "primary up"
     fix, D.1 GAUGES, P1 matrix) merged as PR #89 and was APPROVED: **D.1
     is COMPLETE** (handoff/PR89_D1_Closure_Review.md; section 3.9.7
     there; bench/results/intake-d1-closure-devvm-20261110). **D.2 is
     authorized** as the next slice. Its design rev1 (PR #91) got DESIGN
     DIRECTION APPROVED, IMPLEMENTATION HOLD
     (handoff/PR91_D2_Design_Review.md): 4 blockers plus proof terms.
     Design rev2 (PR #92: exact Out-to-instance binding, quarantine with
     explicit bounded debt, per-member entries, drop to resume) got
     SUBSTANTIALLY APPROVED WITH TWO CORRECTNESS BLOCKERS, IMPLEMENTATION
     HOLD (handoff/PR92_D2_Design_Rev2_Review.md). Design rev3 (PR #93:
     HelloAck identity split from the exact binding SYNC, FINAL removed,
     current-connection SYNC only, fencing before silent retirement,
     blocked-primary timing) got REV3 CORE PROTOCOL APPROVED,
     IMPLEMENTATION HOLD ON TWO NARROW ITEMS
     (handoff/PR93_D2_Design_Rev3_Review.md). Design rev4 (PR #94: SYNC accounting
     barrier, persistent monotonic incarnation generation) is APPROVED and
     **D.2 implementation is AUTHORIZED**
     (handoff/PR94_D2_Design_Rev4_Review.md), in the section 9 commit
     order, as one PR returned for independent review. **D.2 is
     COMPLETE: PR #95 APPROVED and merged** (final review
     handoff/PR95_D2_Implementation_Final_Review.md; validated at
     2bccdbe, product code b77937e; evidence
     bench/results/xnode-d2-review-fixes-devvm-20261110): wire v2, per-(link, member)
     entries, HelloAck plus exact SYNC binding, END frames, quarantine and
     retirement, durable links generation, blocked-primary leave and
     rejoin, heartbeats and silence detection, D.2 GAUGES; X1-X32 with
     X19b, the negatives and P2 are in
     bench/results/xnode-d2-validation-devvm-20261110. The independent
     review of PR #95 ruled CHANGES REQUIRED
     (handoff/PR95_D2_Implementation_Review.md): an explicit generation
     file is now locked (X33), a blocked-bit clear stays pending under a
     full queue (X34), the END layout is specified as implemented and
     checked byte for byte (X35), and ND10 and ND24 are closed by proofs
     I1 and I2 (design 2.9.1; X12c catches ND24). The fixes and the
     rerun gate at 2bccdbe (3 suites 47/47, negatives 42/42) are in
     bench/results/xnode-d2-review-fixes-devvm-20261110. Carried as
     observations (no root cause, not D.2 findings): one paxos c2b
     deadline failure and one F8 links-up timeout; investigate on site
     if either recurs.
     **R640 manifest e reviewed and APPROVED (2026-11-11):**
     bench/manifests/r640-main-20261111.txt, 12 × 32 GB with six of six
     memory channels per socket (R640_TOPOLOGY 2d). Manifest d is retired
     for future evidence; its CP-1A and diagnosis results stay historical.
     bench/pilot_plan.json pins manifest e (that pin is the only change;
     PILOT_PLAN 2 says why). PR #97 APPROVED 2026-11-11 (review at head
     f9c2151, [handoff/PR97_Manifest_Closure_Final_Review.md](handoff/PR97_Manifest_Closure_Final_Review.md)):
     the manifest-baseline gate is CLOSED. R640 S2 pacing re-derivation
     done at merged main 0dbd4c7
     ([bench/results/r640-s2-pacing-20261111/](../bench/results/r640-s2-pacing-20261111/README.md)):
     the legacy 256-ID step is 171.6 us p50 (about 670 ns per ID), the
     batch of 16 is 13.3 us p50 (16.4 p99). The derived values are min 20,
     max 65 and ceiling 155 us, batch 16, step 5 us. The dev-VM max (100)
     and ceiling (250) are not supported on the R640. snc_server has no
     flag for the walk values, so a flags-only change needs review before
     S6. The S6 preregistration, [S6_PREREG.md](S6_PREREG.md), is
     **for review; no S6 data, not GO**. PR #98 merged after its final review
     ([handoff/PR98_S2_Pacing_S6_Prereg_Final_Review.md](handoff/PR98_S2_Pacing_S6_Prereg_Final_Review.md)):
     the characterization and the 20/65/155/5/batch-16 values are APPROVED,
     as are max age 60,000 ms, the pre-S1 comparator 389b623 (run with the
     current net_bench) and 100 ms controller sampling. **S6 NOT GO.** Its
     section 7, the snc_server walk flags, is done
     ([bench/results/s6-pacing-cli-20261111/](../bench/results/s6-pacing-cli-20261111/README.md)).
     PR #99 APPROVED and merged (fbf9ca9;
     [handoff/PR99_S6_Pacing_CLI_Final_Review.md](handoff/PR99_S6_Pacing_CLI_Final_Review.md)):
     S6 pacing CLI plumbing COMPLETE; the TSan waiver is accepted for this
     parser-only slice. The S6 runner `bench/s6.py` (tests/test_s6.py,
     19/19 mutations caught) and the final [S6_PREREG.md](S6_PREREG.md) are
     done and returned for independent review
     ([bench/results/s6-runner-20261111/](../bench/results/s6-runner-20261111/README.md)).
     The current net_bench drives the 389b623 server (a compatibility
     check, not evidence). The runner refuses a real run until a docs-only
     freeze names this PR's merge SHA and a filed GO. Review 1
     (handoff/PR101_S6_Runner_Review1.md) required four fixes: the client exit
     status, no-catch-up sampling, a proven checkpoint in C/C0, and storage
     identity. All four are made at 3fa31ef with 28/28 mutations caught,
     and returned for re-review. PR #101 APPROVED and merged as
     63440b12288f9aae36c5309fa21b759d0c9a36fd
     ([handoff/PR101_S6_Runner_Final_Review.md](handoff/PR101_S6_Runner_Final_Review.md)):
     the runner and preregistration are COMPLETE. The freeze closure records
     that merge SHA as `runner_commit` in bench/s6_frozen.json and S6_PREREG
     1.2/1.3. PR #102 (freeze closure) APPROVED and merged (1567507); the
     S6 freeze is VERIFIED and an explicit **S6 GO** is issued
     ([handoff/S6_R640_GO_20261111.md](handoff/S6_R640_GO_20261111.md)),
     filed as `go_record`. **S6 RAN once** (2026-11-11 18:25-18:44 UTC,
     HEAD e2aab62): verdict **FAIL**, no VOID and no rerun. All three P
     reps fail rule 4 only (total p99.9 14.2-14.7 ms, against 10 ms); rules
     1-3 and 5-7 pass, and the capacity guard holds (median C / median C0 =
     0.991). Evidence:
     [bench/results/s6-r640-20261111/](../bench/results/s6-r640-20261111/README.md).
     The result review (handoff/PR104_S6_Result_Review.md) accepted the
     FAIL and authorized a write-window causal characterization only. It
     ran once (W1/W2 = P with `--ckpt-window 1/2`, 3 reps each; W4 = the S6
     P reps;
     [bench/results/s6-wchar-r640-20261111/](../bench/results/s6-wchar-r640-20261111/README.md)).
     W1 lowers chunk write latency (about 3x), the WAL EWMA peak (4.4 vs
     7 ms, 0 s above high) and mutation p99.9 (12.3 vs 17.5 ms). W2 halves
     write latency but its tail stays near W4. Neither reaches N. Returned
     for review; no W chosen, no controller change, no S6 rerun. The review (handoff/PR105_S6_Write_Window_Review.md)
     confirmed the hypothesis and authorized **REFINE round 1 of 2**: S6
     P/H/C with `--ckpt-window 1`, under unchanged criteria, reusing S6 N and
     C0. It ran once
     ([bench/results/s6-refine1-r640-20261111/](../bench/results/s6-refine1-r640-20261111/README.md)):
     **REFINE #1 PASS**. All three P1 reps pass every rule (p99.9
     9,961,472 ns against 10,000,000, a thin margin; p99 up to 950,272
     against 958,464). Capacity is median C1 4,353,886 against 95% of
     4,016,161. Returned for independent review. Original S6 remains FAIL;
     no CP-1A. PR #106 APPROVED (handoff/PR106_S6_Refine1_Final_Review.md):
     REFINE #1 PASS accepted, original S6 still FAIL, no second rescue
     used. W=1 is the approved R640 Profile-A checkpoint configuration.
     CP-1A stays on HOLD until the pilot carries it. The **CP-1A
     configuration closure** is done and returned for review:
     - `pilot_plan.json` `profiles.A.checkpoint` (new plan SHA-256
       568e9874…);
     - `pilot.py` passes all twelve values;
     - `profile_check.py` refuses any other Profile-A checkpoint
       configuration;
     - [bench/results/cp1a-config-closure-20261111/](../bench/results/cp1a-config-closure-20261111/README.md).

     Next: review, then freeze HEAD and plan hash, then an explicit CP-1A
     GO. PR #107 APPROVED and merged (85cc9b0;
     handoff/PR107_CP1A_Config_Closure_Final_Review.md); CP-1A still HOLD.
     The **freeze interlock** is done and returned for review:
     - `bench/cp1a_frozen.json`;
     - `pilot.py` refuses a real pilot before anything runs, unless the
       runner commit, post-freeze paths, plan and manifest SHA, and a filed
       GO all hold;
     - `runner_commit` and `go_record` are null for now;
     - [bench/results/cp1a-freeze-interlock-20261111/](../bench/results/cp1a-freeze-interlock-20261111/README.md).

     PR #108 APPROVED and merged (4250b32;
     [handoff/PR108_CP1A_Freeze_Interlock_Final_Review.md](handoff/PR108_CP1A_Freeze_Interlock_Final_Review.md)):
     the freeze interlock is COMPLETE. `runner_commit` is frozen to
     `4250b32aa5e1fdfa34f15b56f8e124b4d3cc73e8`; the plan SHA (568e9874...968c7) and manifest e SHA
     (768056bb...c27b6) are unchanged; `go_record` stays null. **Next:**
     final freeze verification, then the explicit CP-1A GO, then the full
     CP-1A from the beginning. PR #109 APPROVED and merged (f3c581f): the
     CP-1A freeze is VERIFIED. The CP-1A GO is filed
     ([handoff/CP1A_R640_GO_20261111.md](handoff/CP1A_R640_GO_20261111.md))
     and set as `go_record`; it takes effect only when this GO-record PR is
     independently approved and merged. The run HEAD must be that merge,
     with no commit in between. PR #110 merged (b2948a3): **CP-1A GO.**
     **CP-1A RAN** at b2948a3 (2026-11-11 21:18 to 2026-11-12 00:28 UTC),
     complete, no abort
     ([bench/results/cp1a-r640-20261111/](../bench/results/cp1a-r640-20261111/README.md)):
     A stable peak 1,090,948 (objective 654,569 at p99 933,888 ns; capacity
     4,031,898), C stable peak 5,775,584 (objective 3,951,715 at p99
     524,288 ns; capacity 6,030,447). A's duration check drifts (60 s and
     longer unsustained by refusals). PR #111 APPROVED and merged
     (8a6684e; [handoff/PR111_CP1A_Result_Final_Review.md](handoff/PR111_CP1A_Result_Final_Review.md)):
     CP-1A evidence VALID and COMPLETE; CRITERIA HOLD for one Profile-A
     duration validation (not REFINE round 2). **Duration validation RAN**
     (preregistered at a5d082b; 2026-11-12 01:59 to 02:23 UTC;
     [bench/results/cp1a-a-duration-r640-20261112/](../bench/results/cp1a-a-duration-r640-20261112/README.md)):
     **PASS**. That is 9/9 sustained, 0 refusals, at 654,569 ops/s; median p99
     60 s 1,474,560, 120 s 1,146,880, 240 s 1,507,328 ns; bound 1,559,875 ns.
     Flagged: this session's p99 is about 1.58 × CP-1A's at the same rate.
     PR #112 APPROVED as evidence (e221225;
     [handoff/PR112_CP1A_Duration_Final_Review.md](handoff/PR112_CP1A_Duration_Final_Review.md)):
     mechanical PASS stands, but **CRITERIA HOLD** for between-session
     nonstationarity and a time/order confound. **Storage-state
     investigation done, read only**
     ([bench/results/r640-storage-state-20261112/](../bench/results/r640-storage-state-20261112/REPORT.md)):
     the data SSD was fully trimmed at 2026-11-11 15:09 UTC, about 6 h before
     CP-1A; no trim since (no `discard` mount option); about 3.8 TB has been
     written since; no device errors or wear; a background medium scan is
     active (79.61%); no cause shown. The next `fstrim.timer` run is
     2026-11-16 00:56 UTC. A method revision is proposed (storage state,
     between-session noise, a Latin-square duration design). PR #113
     APPROVED with one wording correction and merged (449e355;
     [handoff/PR113_Storage_State_Final_Review.md](handoff/PR113_Storage_State_Final_Review.md)):
     storage evidence accepted; **A2-a** (explicit trim + 30 min settle) is
     selected as the campaign start state; CP-1A's A objective must be
     revalidated under it; B is approved with corrections B1-B4. **A0 done**
     2026-11-12 03:54 UTC (`fstrim.timer` disabled and inactive). **The A2-a
     reproducibility validation is preregistered, NOT RUN**
     ([bench/results/a2a-storage-repro-r640/](../bench/results/a2a-storage-repro-r640/PREREG.md)):
     K=5 sessions, 12 runs each at the 654,569 historical anchor. PR #114
     review 1 returned CHANGES REQUIRED
     ([handoff/PR114_A2a_Prereg_Review1.md](handoff/PR114_A2a_Prereg_Review1.md)).
     **Revision 2** makes these changes:
     - a fixed 1.10 sentinel limit, independent of N_raw;
     - a per-session fail-closed environment guard;
     - a proven trim and a judged clean settle (0 sectors on `sdb`; the
       idle baseline holds);
     - stricter capacity validity and fail-closed A1 snapshots;
     - INCOMPLETE vs STOP defined.

     47/47 mutants caught. Review 2
     ([handoff/PR114_A2a_Prereg_Review2.md](handoff/PR114_A2a_Prereg_Review2.md))
     accepted all of that and required one change: both `sync -f` calls
     must fail closed. **Revision 3** does that and adds `fstrim.service`
     inactive to the guard; 54/54 mutants caught. **Next:** independent
     review of revision 3 (expected: A2-a run GO) before the first trim. No performance runs, comparators, CRITERIA
     freeze or REFINE round 2 before that.
     **A2-a run GO was filed (PR #114), but the first morning preflight
     refused: after the 2026-11-12 reboot the data SSD enumerated as `sda`,
     not `sdb`** ([handoff/A2a_Device_Identity_Correction_20261112.md](handoff/A2a_Device_Identity_Correction_20261112.md)).
     No trim and no data; A0 intact. **Revision 4** (for review, NOT RUN)
     replaces every kernel-name dependency with persistent identity:
     filesystem UUID `3bf857c8-...`, SSD model/serial/WWN, by-id root
     commands, a dynamically resolved diskstats name, and mapping re-checks
     in each session; 29/29 new mutants caught. **Next:** independent review
     of revision 4; sudoers install and the run only after that.
     **A2-a RESULT (PR #116 GO; ran 2026-11-12 16:05 to 19:57 UTC): STOP,
     complete and valid** ([RESULT.md](../bench/results/a2a-storage-repro-r640/RESULT.md)).
     K=5, 60 of 60 runs; every guard, trim, sync and settle check passed.
     The only STOP reason is the supplementary multimodal throughput
     signal (session-2 median 4.357 M vs 3.997 to 4.034 M for the other
     four: gap 322,958 > 2 x 108,520). All CVs under 10% (between: p99 1.4%,
     thr 3.75%; within: p99 4.2%, thr 1.2%), sentinels at most 1.053,
     N_raw 0.125, anchor median p99 983,040 ns. **PR #117 merged; STOP
     accepted.** Read-only session-2 postmortem (for review):
     [REPORT.md](../bench/results/a2a-session2-postmortem-20261112/REPORT.md).
     No host-state cause found in the existing telemetry (sysstat is 10 min,
     no frequency data); the only discriminator is server batching: all 5
     session-2 capacity runs have frames/recv 15.6 to 15.8 vs 13.2 to 13.9
     in the other 20. **PR #118 merged.** Next, preregistered but not run:
     [capacity-state characterization](../bench/results/a2a-capacity-state-prereg-20261112/PREREG.md)
     (K=5, 5 runs per session, perf / sar / numa_maps instrumentation;
     needs reviewer action on proposed sudoers entries). Nothing else is
     authorized.
     **Capacity-state characterization RESULT (ran 11-12 22:59 to 11-13 ~02:10 UTC): one state only**
     ([RESULT.md](../bench/results/a2a-capacity-state-r640/RESULT.md)). 25 of 25 runs complete;
     all 15 capacity runs are large-batch (frames/recv 15.4 to 15.9), none normal, in all 5 sessions;
     separation not evaluable; per the prereg nothing is rerun. Instrument flag: server recvfrom
     tracepoint is 0.81 to 0.82 of the server-log-implied count in every run (limit 3%). The
     instrumentation is a possible observer effect (accepted in the prereg); no cause claimed.
     sar.sa binaries (350 MB) not committed; hashes in SHA256SUMS. Nothing else authorized.
     **PR #120 merged. PR #121 (for review): repository-wide architecture and evidence audit**
     ([ARCHITECTURE_EVIDENCE_AUDIT_20261113.md](ARCHITECTURE_EVIDENCE_AUDIT_20261113.md); documentation only).
     Findings: durability evidence is process-kill only and a mid-log corruption in the last WAL segment is
     silently dropped; one batched/unbatched cross-shard reorder path exists; no event abstraction (follow-ups only,
     no timer); no auth, no CI; SNC has no PostgreSQL persistence (baseline only). The PR #120 recvfrom ratio is
     largely a whole-process-versus-window denominator error in the check, not evidence of an observer effect.
     **Revision 2 after independent QA (merge held by the reviewer):** four defects confirmed by running them: D1
     cross-shard overtaking (200/200 in process; shipped clients route to the owner), D2 silent loss of acknowledged
     writes on last-segment WAL corruption (49 of 100 survive, exit 0, `torn_tails` never surfaced), D3 `client_id` reuse
     returns a false `OK, replayed`, D4 no authentication and admin/witness/seed/node-link ports on all interfaces. The
     migration double-apply claim is narrowed to a plausible risk (the shipped client is protected). `test_pilot` is
     deterministically stale; `test_intake` is load-slow, not shown flaky. Roadmap: minimal CI first (M1-0), confirmed
     defects before new functionality; M1 defects and durability, M2 retry/migration/delivery semantics and application
     surface, M3 security and operability. No PostgreSQL dependency exists or is proposed. Nothing is implemented.
     **PR #121 merged (86a5668). PR #122 (for review): M1-0 minimal CI** ([CI.md](CI.md); evidence
     [ci-m1-0-evidence/](ci-m1-0-evidence/README.md)). GitHub Actions on hosted ubuntu-24.04: fast tier
     (`ctest -LE slow -j1`, 40 tests) on every PR and push to main; full suite (49) on main, nightly, on demand.
     Serial because parallel runs interfered (rate timing; port collision). `test_pilot` stale assertion corrected
     to the committed GO state (frozen artifacts unchanged). Fast tier green on GitHub (40/40, about 7 min job);
     full suite 49/49 serially on a 4-vCPU container (28.9 min); the gate went red on a deliberate regression.
     Consequence: after merge a real CP-1A pilot from main refuses until a new freeze. No production change.
     **PR #122 merged; its first hosted full run failed 47/49; diagnosis PR #125 merged. F1 (for review):**
     the q10 primary liveness failure is a starved CPU, not a protocol defect
     ([F1_Q10_LIVENESS_ROOT_CAUSE.md](F1_Q10_LIVENESS_ROOT_CAUSE.md)). Pinned shard loops calling `sched_yield`
     with I/O in flight starved the CPU's I/O completion kernel threads on hosted 7.0 kernels, so a primary's and
     its standby's WAL writes stalled together. Fix: once the oldest in-flight op is 1 ms old, the pause sleeps
     (REFINE of `io_yield_us`). Hosted q10 20/100 failed before, 0/200 after; local throughput unchanged.
     **F1 merged (PR #126, 37cdf51).** Checkpoint failover blocking (for review,
     [CHECKPOINT_FAILOVER.md](CHECKPOINT_FAILOVER.md)): `snc_server` ran each periodic checkpoint on the main loop
     that asks the witnesses for DEGRADE, so a standby lost mid-checkpoint was granted away only when the checkpoint
     ended. The checkpoint now runs on its own thread (REFINE); with a held checkpoint the grant came in 0.55 s, where
     before none came in 20 s. A promotion still waits for the standby's own running checkpoint (S3.3, by design).
     **PR #127 merged (2532f40).** `test_migrate` hosted failures (for review,
     [TEST_MIGRATE_ROOT_CAUSE.md](TEST_MIGRATE_ROOT_CAUSE.md)): CPU starvation from the test's own placement, not a
     protocol defect. Its 3 lanes put 12 nodes' shard 0 on CPU 0 and shard 1 on CPU 1, and on hosted 7.0 kernels the
     CPUs' WAL completion threads got no time. Fix (REFINE of the harness only): shards spread round the allowed CPUs,
     lanes from the CPU count (2 on 4 CPUs), and a spread check in every scenario. Hosted 101/324 rounds failed
     before, 0/96 after. **PR #128 merged (1701c5d).** Connection churn (for review,
     [TEST_MIGRATE_CONNECTION_CHURN.md](TEST_MIGRATE_CONNECTION_CHURN.md)): every control request opens its own TCP
     connection, so one `test_migrate` run leaves about 90k to 107k entries in a hosted 262144-entry conntrack table
     for 120 s; a third run back to back filled it and failed mid-scenario (6 of 10). `test_migrate` now refuses a
     run the table cannot hold, at once and saying why (REFINE); hosted 0 drops after. Persistent control
     connections are proposed for review (RECONSIDER), not started. **PR #129 merged (03849c3).** Persistent
     control connections, design only (for review, [CONTROL_CONNECTIONS_DESIGN.md](CONTROL_CONNECTIONS_DESIGN.md)):
     opt-in keep-alive negotiated per connection (`KEEP 1` handshake, `K <seq>` requests), one request at a
     time, RST close on any failure, read-only retry only, LRU idle eviction, a kill switch. Revisions 3 and 4
     (cody's PR #130 review, then QA): HEALTH, promotion's placement and lease calls, every Paxos request but the
     placement poll's READ, and the rest of the HA decision path stay one-shot; timeouts are ambiguous outcomes, not
     proof of non-execution. A new count shows the test's own probe makes 81% of `test_migrate`'s control
     connections. **PR #130 merged (7c54806)**, documentation only. HEALTH baseline (approved, PR #132,
     [HEALTH_BASELINE.md](HEALTH_BASELINE.md)): measurement and test hooks only (`ha::ask` trace per caller and verb,
     `DEBUG ACCEPT-HOLD`, `adm_accept_fail`), no request handling changed. On main, 10 trials each, suspect at
     1055-1084 ms after SIGKILL and 1238-1276 ms after SIGSTOP, partition, accept stall or EMFILE (failover 1000,
     poll 100); every HA-path request one-shot. The design's A2(b) detection bound (+2 × poll) is tighter than main
     itself: cody's PR #132 review split A2's timing into measured behavior, regression tolerance (each max within
     one poll of main's) and intended guarantee (design 5.1); runtime tracing accepted with its overhead measured
     (under 1 ns per scope when off). **Open item O1 (correctness, to investigate):** a SIGSTOPped old primary,
     resumed after its standby's promotion, still reports `role=p` at its old term. K0 authorized next. R1 multi-process CPU
     placement (for review, [CPU_PLACEMENT_R1.md](CPU_PLACEMENT_R1.md)): every thread's placement inventoried; only
     the catch-up-from-disk reader moved itself, to CPUs `0..nprocs-1`, so under `taskset` it ran on CPUs the
     process was never given (D1). Fixed (REFINE): the reader takes the CPUs `Engine::start_` was called with; a
     new `test_reader_placement` fails on main and passes. The stacking itself (P1: several processes put shard
     *i* on the same CPU) is KEEP for one node per host and a stated limit outside it; slices proposed, not
     started: D2-a (`snc_server`'s default shard count uses the host's CPU count, a second defect found in QA),
     R1-a (per-CPU locks so processes avoid or refuse each other's CPUs), R1-b, R1-c, R2-a. **PR #133 approved by cody.** **D2-a (approved, PR #135,
     [CPU_PLACEMENT_R1.md](CPU_PLACEMENT_R1.md) section 7):** `snc_server`'s default shard count (no `--shards`, no
     `--cpus`) is now the size of the process's CPU affinity set, not the host's online count (REFINE); under one
     CPU of 4 it started 4 shards, now 1. New `test_default_shards`. Operator effects stated (restart remaps; a
     primary/standby or cluster member started without `--shards` under different sets now mismatches). QA found
     D3 (cluster/control default should come from the map), D4 (an Engine-constructor refusal aborts
     `snc_server`) and D5 (a shard-count refusal is quiet and a sync primary degrades to one copy): proposed,
     not started.
     **K0 (approved, PR #134, [K0_TEST_PROBE.md](K0_TEST_PROBE.md)):** the admin server accepts `KEEP 1` and kept
     `K <seq>` requests (handback through an eventfd, a separate idle set capped at min(64, NOFILE/16), LRU
     eviction, protocol errors close), `--no-keep`, and a client `ha::Conn` used only by test_migrate's probe
     and `node_info`; `SNC_HA_KEEP=0` turns it off. HEALTH and the HA path stay one-shot. A2 rerun, 10 trials:
     every scenario within the 5.1 tolerance. A harness flaw (a descriptor hole) had inflated main's recorded
     EMFILE times; corrected on main to 1028-1056 ms detection (merged with the approved PR). K1 waits for the shard-count work (D3-D5) and cody's explicit go.
     **D3 (approved, PR #136, [SHARD_COUNT_D3.md](SHARD_COUNT_D3.md)):** in `--cluster`/`--control` mode a member
     without `--shards`/`--cpus` takes its group's shard count; a disagreeing `--shards`, `--cpus`, `--group` or
     `--member` is refused with exit 2 instead of aborting; a cluster member's data directory with another
     shard count is refused (exit 1, nothing written) instead of silently remapped. New `test_cluster_shards`
     (K1-K7). Dependency order checked: D3, then D4, then D5 (independent).
     **D4 (merged, PR #137 e1594bd after a green full suite on its final head 5010bec, run 43793041721; [STARTUP_ERRORS_D4.md](STARTUP_ERRORS_D4.md); reviews in [handoff/PR137_D4_Startup_Errors_Review_Approval.md](handoff/PR137_D4_Startup_Errors_Review_Approval.md) and [handoff/PR137_141_Codex_Final_Review.md](handoff/PR137_141_Codex_Final_Review.md)):** a configuration refused at startup
     (malformed `--cluster`, an environment override or timer the engine refuses, a non-hex `--space-uuid`,
     more than 256 shards) exits 2 with its reason instead of aborting (SIGABRT). New `test_startup_errors`
     (E1-E6). Proposed, not started: D4-b (listener aborts: busy port, hostname `--host`), D4-c (validate
     before `--control`/`--rejoin` side effects). D5 not started.
     **Open, tracked (not started; wait for cody's go):**
     - **T-X7: `test_xnode_proc` x7 test-readiness race** (Codex, final review of #137: track separately, not
       part of #137's startup handling). x7 kills group 1's primary at a fixed time under load without checking
       that the group is still READY; a primary killed while NOT READY is on record is correctly not replaced,
       so the test then times out. Mechanism reproduced (`tests/probe_x7_not_ready.py`); the one CI failure's
       logs are gone, so it is the reproduced mechanism, not proof of that run's cause. Proposed fix: wait for
       READY before the kill and name the NOT READY case.
     - **T-X7B: `test_xnode_proc` x7b liveness failure** (one CI run, 43783722134): 16 requests unanswered 60 s
       after the end, 156 client failovers; whether a resumed old primary acknowledged writes (AFR-F-04) is
       not settled. Its balance mismatch may be a harness gap: `snc_load` drops abandoned in-flight requests
       instead of recording them as in doubt.
     - **Test tooling:** `snc_load` to count abandoned requests as in doubt; CI to keep failed tests'
       directories as artifacts.
     **AFR-S-2 listener exposure (approved with conditions, met; PR #141, [LISTENER_EXPOSURE.md](LISTENER_EXPOSURE.md)):** interim
     mitigation of AFR-F-02. Every `snc_server` listener (data, admin, seed, node links, standby replication)
     binds `--host`, default `127.0.0.1`; `snc_witness --host` likewise; the `--control` fallback to `0.0.0.0` is
     gone; a cluster member or replicated witness whose own map/peers address is not loopback is refused
     without `--host`. `AUDIT NAME` writes only a plain file name inside `--audit-dir`. No authentication yet:
     PROMOTE, forged COMMIT, replication Hello and identity items stay open for the guarantees spec.
     F2 to F4 not started.
     **AFR-D-07 port authentication ([PORT_AUTHENTICATION_DESIGN.md](PORT_AUTHENTICATION_DESIGN.md)
     rev 6, PA-1..PA-6 accepted by cody 2026-12-15). Slice S1 merged (PR #332):** mutual TLS 1.3 (static upstream
     OpenSSL 3.5.10 LTS) on replication, seed, node links and witness channels, with expected names on every dial
     and member-only Paxos acceptor verbs. Without `--tls-dir` every bind and dial is loopback only.
     **Slice S2 (merged #344, `ddc8632`, 2026-12-16):** the admin port and every dial to it (witness
     watcher, `--rejoin`, `--adopt-role` checks, slot-move driver, `snc_ctl move`), named `NAME@HOST:ADMIN` or
     `node-<NodeID>` from the map; TLS failover and rejoin work, also under a handshake flood from unknown addresses, which still locks out operators at such addresses (design section 18).
     **Slice S3 (merged #357, `3b83346`, 2026-12-17):** the client port and the C++ clients; TLS cost on loopback 0.92-0.95x throughput,
     1.00-1.15x p99 over three runs; under a ClientHello flood established clients lose 0.68x / 4.1x p99 against
     plain under the same flood on the dev VM (open limit, cause unproven); the first R640 run is INCOMPLETE (flood
     generator not matched between modes); the second, with a fixed-rate flood, passed both limits (0.987x / 1.016x
     p99 without a flood, 0.948x / 1.016x under it). The process tests run in TLS mode (`ctest -L tls_suite`, CI
     job `tls`); that run found and fixed a 5 ms handshake pickup tick, and leaves one-shot TLS asks at about 2.4 ms
     of handshake CPU, which puts `test_s1` health at its 60 s move deadline (open, design section 19). Delayed-first-byte and byte-stall stray cases stay UNRESOLVED (AFR-R-21).
     **SNC-AFR-001 architecture foundation review, Phase 1 (approved, PR #138, [handoff](handoff/PR138_AFR001_Phase1_Codex_Approval.md); [AFR_001_INVENTORY.md](AFR_001_INVENTORY.md)):**
     read-only inventory and immediately critical findings; no code changed. audit-D1 to D4 are still open and
     audit-D2 and audit-D4 are wider than recorded (AFR-F-01: a damaged first record makes recovery delete the
     segment, a zeroed block or unknown record type truncates silently, LSNs are reused; AFR-F-02: `AUDIT PATH`
     truncates any writable file, forged Paxos `COMMIT` is persisted as chosen). Slices AFR-S-1 to S-3 proposed,
     not started. **Phase 2 (authorized by cody 2026-11-16): [SNC_GUARANTEES.md](SNC_GUARANTEES.md) PROPOSED, in review**
     (64 guarantees, 32 proposed rulings, 15 decisions; revision 1 after Codex's review; nothing accepted; no code changed).
     D.2 (cross-node) is its own reviewed slice, required before S6
     ([handoff/CP1A_Pilot_Abort_For_Review.md](handoff/CP1A_Pilot_Abort_For_Review.md)),
     then the SNC Experimental Baseline: a fixed commit, machine manifests,
     and pre-registered failure criteria.
  5. The falsification program.
  6. The decision.
- **Readiness review (approved with corrections, PR #45).** It set:
  - profiles A (LOCAL_DURABLE), B (SYNC HA), C (memory ceiling) and an
    optional D (async, manual failover);
  - R08 handled by excluding automatic async failover;
  - R11 handled by a bounded retry horizon proven by a test, with the
    TTL left at its default;
  - seven pre-baseline tests;
  - pre-registered GO / REFINE / NARROW / STOP rules.

  It found no blocker for these profiles. Two items (checkpoint × lost
  standby, blocked sync × memory) become blockers for Profile B's
  failure runs if their tests reproduce the hazard.
- **Pre-baseline test results (2026-11-05,
  [BASELINE_READINESS.md](BASELINE_READINESS.md)).**
  - **Pass:** T-Q1, T-Q2, T-Q4, T-Q10 and T-H (`bench/profile_check.py`,
    used by `lab.py`).
  - **Three Profile B BLOCKERS were reproduced (B1, B2, B3), and all three
    are FIXED (2026-11-05,
    [BASELINE_READINESS.md](BASELINE_READINESS.md) section 10), awaiting
    cody's and Codex's review:**
    - B1: a checkpoint waits only for local WAL durability, so a sync
      primary whose standby dies no longer wedges (q3_runtime20: 20/20).
    - B2: a standby is promotable only once proven in sync. The witnesses
      record NOT READY on learn, promotion, grant, reseed, regression and
      every primary start; only READY from the current term, naming the
      NOT READY it follows, clears it (section 11)
      ([SYNC_READINESS.md](SYNC_READINESS.md)). There is no witness state
      format change.
    - B3: a cancelled catch-up reader stops producing, and stops scanning
      too. The ack timeout no longer counts the primary's own disk reads
      or pacing, which also fixes F5 (catch-up below 2 MiB/s livelocked).
    - Fresh suites on the final code: release, ASan+UBSan and TSan each
      28/28 (release after a test-only probe fix), zero sanitizer reports.
  - **Findings:**
    - F1: replication retention after a grant must be declared (to be
      measured on the R640).
    - F2: done. The R11 contract is "every in-doubt resend before session
      expiry", enforced per run by `net_bench --retry-claim-ttl-s`.
    - F6: degraded mode has no back-pressure, so a group can stay NOT
      READY (unavailable for failover, never unsafe).
    - F7: with a stopped witness, readiness takes longer (about 4.5 s
      per READY attempt), and all of a witness's machines share one
      proposal queue with no expiry. Liveness only (SYNC_READINESS 7.5).
    - F8 (characterized 2026-11-05, [PAXOS_BALLOTS.md](PAXOS_BALLOTS.md)):
      a restarted witness does reuse ballots (clock stepped back), but the
      acceptors' persisted promises refuse them; no second value can be
      chosen (proof section 4, tests C1 to C3). **Approved (PR #51
      review): a non-blocking liveness note**; C1 to C3 stay as
      regressions.
    - **F9: a witness that loses its acceptor state** (state file
      deleted or restored from an older copy, restarted in place) **can
      let two values be chosen** in one instance. For the initial
      Profile B it is a configuration/recovery exclusion after the
      hardening of PAXOS_BALLOTS section 9 (G1 `--new-state`, G2
      campaign guard, F10, F11, fatal persistence; approved, PRs #52
      and #53). **Not solved for enterprise:** witness restore and
      replacement need the recovering-acceptor design (section 7, not
      built).
  - **The delayed-SYNCED window (PR #49 review) is CLOSED (2026-11-05,
    [BASELINE_READINESS.md](BASELINE_READINESS.md) section 11), approved
    (PR #50).** Every NOT READY is a fresh chosen version; READY names it
    (`after=N`) and is chosen only on exactly that state; SYNCED is
    refused. Characterized before the fix (2,000/2,000 accounts lost
    acknowledged deposits), V1 to V10 pass, no witness state format
    change. Mixed versions: new nodes never become READY through old witnesses
    only (fail safe); the protected claim needs every node and witness
    upgraded, witnesses first.
  - **X1 implemented:** wire kind `INDEX` exposes `index_lookup` with its
    semantics unchanged (EXPERIMENTAL_BASELINE section 4).
  - **The delayed-SYNCED window fix (PR #50) is approved.** F8/F9 were
    decided in the PR #51 review; the witness hardening (PR #52) and its
    corrections (PR #53: G2 at campaign boundaries, a clean full Release
    run 32 / 32) are approved.
  - **CORRECTNESS BASELINE: READY FOR CAMPAIGN PREPARATION (PR #53
    review, 2026-11-06). FULL EXPERIMENTAL BASELINE: NOT YET FROZEN**
    (EXPERIMENTAL_BASELINE section 11). The main R640 is described in
    [R640_TOPOLOGY.md](R640_TOPOLOGY.md) (manifests a-c; d, with the
    `performance` governor, still to capture).
  - **CP-1A, corrected per the PR #61 review:**
    - `net_bench --rate` (open loop, latency from the intended send time)
      and `--mix` (exact shares of total ops);
    - `bench/pilot.py` runs an open-loop rate sweep with the exact rule of
      [PILOT_PLAN.md](PILOT_PLAN.md), with explicit PILOT-L/PILOT-X
      allocations.
    - The R640 draft's stopped run is quarantined as invalid.
    - The plan, manifest d and the dev-VM evidence are APPROVED (PR #61
      final review, with C1-C3 applied). **The real pilot still needs an
      explicit GO.**
    - No comparative benchmarks before `CRITERIA.md`.
- **Future architecture vision (not authorized):** cody's and Codex's
  v2 vision is filed with a core review in
  [FUTURE_ARCHITECTURE.md](FUTURE_ARCHITECTURE.md).
- **Direction question reopened (cody, 2026-11-22):** full OS, agent runtime, SDK or hybrid is open again, and
  evidence comes first ([handoff/SNC_Next_Research_Direction_20261122.txt](handoff/SNC_Next_Research_Direction_20261122.txt)).
  The bounded comparison plan, Track A (agent runtime against DBOS, Restate, Temporal, LangGraph) and Track B (two
  decisive state-native benchmarks), is [DIRECTION_COMPARISON_PLAN.md](DIRECTION_COMPARISON_PLAN.md). Codex
  approved revision 3 for documentation merge ([handoff/PR186_Codex_Review_rev3.md](handoff/PR186_Codex_Review_rev3.md)).
  Merged as #186. **cody decided P-G1 and P-B on 2026-11-22 03:16 UTC**
  ([handoff/PR186_Owner_Decisions.md](handoff/PR186_Owner_Decisions.md)): the thresholds and scope are approved, and
  the Track B harness and R640 runs may proceed, starting with durability and equivalence checks. Criteria:
  [bench/results/dc1-trackb/CRITERIA.md](../bench/results/dc1-trackb/CRITERIA.md), approved but not yet frozen. First
  R640 card: [r640/TB0_DEVICE_FACTS.md](r640/TB0_DEVICE_FACTS.md). P-A, G3, engine changes, replication, raft-rs and
  production dependencies are not decided; Codex's six before-testing conditions apply.
- **Direction assessment (2026-12-07, PROPOSED, merged as docs; adopts nothing):** [DIRECTION_COMPARISON_REPORT.md](DIRECTION_COMPARISON_REPORT.md),
  Codex review [handoff/PR246_Codex_Review.md](handoff/PR246_Codex_Review.md). Track A formal row 1; AR-1 G3 NARROW;
  B2 gated by Restate RS-02 (OB-02 diagnostic), both pairs UNRESOLVED; B1 not run; so no new implementation direction
  is established. Measured: SNC 39,132 settled ops/s at 10 ms p99 (≥ 15.6x RS-02), recovery 1.745 s. Three separate
  owner decisions open: pause implementation commitments pending demand validation; defer or cancel B1; authorize a
  demand investigation with preregistered criteria. No new engineering scope.
- **Owner decisions 2026-12-07** ([handoff/DIRECTION_Owner_Decisions_20261207.md](handoff/DIRECTION_Owner_Decisions_20261207.md),
  cody: "im going with your recs"): (1) new implementation commitments PAUSED pending demand validation; (2) B1
  DEFERRED, not cancelled; (3) a time-boxed demand check approved in principle. Its criteria are PROPOSED in
  [DEMAND_CHECK_PREREG.md](DEMAND_CHECK_PREREG.md) (revision 2 after Codex's review of #247,
  [handoff/PR247_Codex_Review.md](handoff/PR247_Codex_Review.md)); no outreach until cody approves them.
- **Track B B1 CLOSED (2026-12-13):** B1: QUALIFIED NARROW — numerical PASS thresholds exceeded. SNC Profile A
  214,323 / 106,576 ops/s vs PostgreSQL 18 PG-11 20,885 / 11,325 ops/s at 0% / 20% transfers (10.26x, 9.41x); the
  PostgreSQL rule caps PASS at NARROW. Confirmation-window deviation (SNC 120 s vs PostgreSQL 133 s at 20%) disclosed,
  non-material per Codex, not rerun. cody approved closure 2026-12-13 01:29:39 UTC
  ([handoff/TRACK_B_B1_Closure_Owner_Decision.md](handoff/TRACK_B_B1_Closure_Owner_Decision.md); record
  [handoff/TRACK_B_B1_Closure_Record.md](handoff/TRACK_B_B1_Closure_Record.md)). The C++ benchmark pin is lifted;
  integration of #266, #268, #267, #269 follows
  [handoff/POST_B1_CXX_INTEGRATION_PLAN.md](handoff/POST_B1_CXX_INTEGRATION_PLAN.md). Original B1 evidence and the
  frozen C++ baseline (25316b6) are preserved.
- **AFR-R-36 (outside review "Claude Duet", 2026-12-14, PROPOSED):** index lookups answer from undurable writes
  (reproduced, wider than reported). cody chose the U-7 rule as the contract direction and approved design D1-D7
  (2026-12-15); the C++ fix is merged (#309, 141cc6c7; Codex and Duet approved ccb80b07)
  ([AFR_R36_INDEX_DESIGN.md](AFR_R36_INDEX_DESIGN.md) section 8). Updating R-5 and AFR-G-29 to match is a separate
  step for review.
- **Outside review "Claude Duet" (2026-12-14):** two claimed C++ defects, both reproduced with real processes.
  AFR-R-37 (a history file with 65536 streams hangs startup, low) is fixed (#280, Codex approved, with
  regression T15). AFR-R-36 (index lookups answer from undurable writes) is recorded separately. Its QA
  found AFR-R-38: noncanonical `wal/` names (`s-01`, `s+00`) were parsed with `atoi`; startup now refuses
  any entry other than `s000`..`s255` before writing anything (test_afr_r33 T16, #353 merged).
  AFR-R-39: an oversized history file was read whole before its size check; history, lease_authority
  and superblock reads now refuse a file above the format's size unread (test_afr_r33 T17, #360 merged).
  AFR-R-46: recovery no longer reads a WAL stream it cannot list, or a newest segment it cannot open, as
  empty (test_afr_r33 T18, #367 merged). AFR-R-47: a noncanonical segment name could alias a live segment, which
  checkpoint reclaim then deleted; only canonical names and `spare.tmp` are accepted now (T19, T20, #382 merged).
  AFR-R-48: a stray file under a canonical segment name could get the live segment reclaimed and skipped at
  recovery; both now need the next segment's header to check out (T22, T23, #415 merged).
  AFR-R-49: a SIGKILLed process's in-flight io_uring WAL write could land after the reap; writers now flock
  every ring-written file and a start waits for those locks before reading, with an `io_fence` marker for
  upgrades (test_io_fence, #431 merged; R640 evidence in docs/r640/AFR_R49_T3.md).
- **AFR-R-09, stale reads from a cut-off primary:** fixed for a sync pair with witnesses by the primary
  lease (#620, `b0ff1f3f`, 2026-12-24; design [AFR_PRIMARY_LEASE_DESIGN.md](AFR_PRIMARY_LEASE_DESIGN.md), PL-1..PL-6
  accepted by cody 2026-12-23). Without a lease or NOT READY on record a primary answers newly admitted requests `E_STALE` (on the
  lease path within 0.9 s of a cut by its own clock, at most 0.948 s real at ρ = 5%); promotion waits out grants; a replicated start takes at least 1 s. Wire SNCREPL5: upgrading a pair
  is a cutover ([REPLICATION.md](REPLICATION.md), "Primary lease"). Async and witness-less pairs keep the gap
  (AFR-R-10, R-11): since PL-6 `snc_server` refuses them at start unless `--accept-acked-write-loss`.
- **AFR-R-58, writes admitted on one copy by default:** fixed for a pair or group with witnesses (#717, #719, #721,
  2026-12-27; decisions TC-1..TC-6 `docs/handoff/TC_Two_Copy_Owner_Decision.md`, build go
  `docs/handoff/TC_Build_Go.md`). The OK of a DURABLE write means both copies hold it, for a resend
  too; one sent as APPLIED is outside this. With the standby away a primary that holds authority (its lease, or NOT
  READY on record) serves reads of state both copies held or it recovered, and writes wait, after a failover until the
  failed node has rejoined. `--witness` needs `--replica-of` on every
  node. STATUS reports `min_copies`, `achievable`, `writes_waiting` and `reduced`. There is no one-copy setting
  ([REPLICATION.md](REPLICATION.md), "What STATUS says about copies").
- **AFR-R-56, a restarted primary discards its standby's newer copy:** fixed for a sync pair with witnesses
  (#689, #692, #696, 2026-12-27; build go BP-1..BP-4, `docs/handoff/AFR_R56_Build_Go.md`). A restarted standby is
  promoted only on proof from a primary of its term in its current process (`PROMOTE <term> <uuid>`, checked where it
  executes); a restarted primary probes its standby before it serves, yields if the standby is ahead, holds on a
  conflict (`ha-hold`), and never serves on an unanswered probe. That is automatic; the operator's
`--resume-single-copy <term>` and `PROMOTE FORCE` are explicit exceptions that accept possible loss. Wire SNCREPL6:
  upgrading is a cutover. Operator runbook and exit statuses: [REPLICATION.md](REPLICATION.md), "Restart yield and
  promotion proof". `case3.py` and `reverse.py` now lose nothing (3 of 3 each).
- **AFR-R-04, a request overtakes an earlier one from the same caller:** fixed in C++. Requests from
  one caller to one owner shard are executed in the order they were issued (AFR-G-19; design
  [AFR_REQUEST_ORDER_DESIGN.md](AFR_REQUEST_ORDER_DESIGN.md), [owner decision](handoff/AFR_R04_Owner_Decision.md)).
  AFR-R-57 (a refused batch corrupted by its own completions) is fixed too. Cost in section 5 of the design.
- **AFR-R-59, a primary restarted on an empty directory hides acknowledged data:** fixed in C++ for groups with witnesses
  ([design](AFR_EMPTY_PRIMARY.md), [owner decision](handoff/AFR_R59_Owner_Decision.md)). Under `--control`, a primary
  whose directory has no superblock starts only if the witnesses have no primary on record for its group; otherwise it
  exits 12 ([REPLICATION.md](REPLICATION.md), "Emptied primary"). A new
  group's primary answers no client until a witness majority has recorded it (ED-7). Open: groups without witnesses.
  Never reseed a standby because an empty primary asks.
- **AFR-R-60, a returned node that can never take over:** fixed (#739, #748). A failed primary that returned with plain
  `--standby` kept its older term, so the pair was recorded READY but the standby was never promoted; without witnesses
  both nodes could acknowledge writes at one term. A standby now makes its primary's newer term durable before it
  answers. Upgrade witnesses before nodes; on an older build return a failed node with `--rejoin`
  ([AFR_STANDBY_TERM.md](AFR_STANDBY_TERM.md), [build go](handoff/AFR_R60_Build_Go.md)).
- **AFR-R-61, a request applied twice after a failover:** fixed in C++ for pairs with witnesses. A primary cut off from its
  standby and the witnesses, with over 1,024 follow-ups on a shard, answered "overloaded"; it now answers `E_STALE`, and the
  client sends the same request to the new primary. Upgrade the standby, wait for READY, then the primary; the pair is
  covered once both run it ([AFR_STALE_REFUSAL.md](AFR_STALE_REFUSAL.md)).
- **AFR-R-62, a late copy of a refused request:** fixed in C++. A refused request could still run if an earlier, unanswered copy of
  it arrived later, and then once more if the client had sent it as new. A session now runs only from its newest connection, and
  `net::Client` checks that every connection reaches a primary. Upgrade nodes and clients in any order; it holds once both
  have it ([AFR_LATE_COPY.md](AFR_LATE_COPY.md)).
- **Agent runtime, the focused first product (decided 2026-11-21, limited):**
  cody accepted OD-P1 to OD-P7 with one "yes" to the limited forms, per the reading recorded in
  [handoff/PR183_Owner_Decisions.md](handoff/PR183_Owner_Decisions.md).
  - The focused agent runtime (S1) is the proposed first product
    ([adr/SNC-ADR-PRODUCT-001.md](adr/SNC-ADR-PRODUCT-001.md),
    [AGENT_RUNTIME_DECISION_PACKAGE.md](AGENT_RUNTIME_DECISION_PACKAGE.md)).
  - The scope freeze above is lifted for S1 only. Multi-tenancy and security stay frozen.
  - General-SNC falsification is suspended, not concluded.
  - PostgreSQL and DBOS Python are AR-1 experiment tools only.
  - The AR-1 preregistration ([AR1_PREREG.md](AR1_PREREG.md), revision 2) is merged with Codex's G1 sign-off
    ([handoff/PR184_Rev2_Codex_Review.md](handoff/PR184_Rev2_Codex_Review.md)). Nothing has run.
  - cody said "go" to G2 on 2026-11-21 ([handoff/PR184_G2_Owner_Decision.md](handoff/PR184_G2_Owner_Decision.md)).
    Codex held the first G2 report ([handoff/PR185_Codex_Review.md](handoff/PR185_Codex_Review.md)). The corrected
    evidence is in [experiments/ar1/results/G2_REPORT.md](../experiments/ar1/results/G2_REPORT.md), under prereg
    revision 3 (ACCEPTED 2026-11-22 with the U-7 ruling, [handoff/PR185_Rev3_Owner_Decision.md](handoff/PR185_Rev3_Owner_Decision.md); revision 2 kept in [AR1_PREREG_REV2.md](AR1_PREREG_REV2.md)). Phase 0 passes, including the
    new C-7b page-boundary check. SNC passes 256 of 256 bring-up runs, reaches all 128 points and exercises every
    clause. 14 of 14 mutations are flagged at every seed.
  - PR #185 merged. cody gave the G3 go on 2026-11-23 ([handoff/AR1_G3_Owner_Decision.md](handoff/AR1_G3_Owner_Decision.md)).
  - G3 was frozen at `575f493` ([handoff/AR1_G3_Freeze.md](handoff/AR1_G3_Freeze.md)) and ran on a dedicated VM
    on 2026-11-27. **Outcome: NARROW** ([experiments/ar1/results/G3_REPORT.md](../experiments/ar1/results/G3_REPORT.md)).
    Phase 0 passed. Adequacy flagged 14 of 14 mutations. SNC and plain DBOS step 2 each passed 2,560 of 2,560 runs.
    Plain step 2 needed 284 added lines (L = 300). B held at 4.7 ms per consequential commit at p50.
  - Codex's final review accepted NARROW ([handoff/AR1_G3_Outcome_Accepted.md](handoff/AR1_G3_Outcome_Accepted.md)). There is no direction change, and no S1 runtime work.
  - **Now:** Track A. cody gave P-A on 2026-11-27 ([handoff/TRACK_A_PA_Owner_Decision.md](handoff/TRACK_A_PA_Owner_Decision.md)). The execution plan ([TRACK_A_EXECUTION_PLAN.md](TRACK_A_EXECUTION_PLAN.md)) and `bench/results/dc1-tracka/CRITERIA.md` are approved, and CRITERIA.md is FROZEN at `8a0f787` ([handoff/TRACK_A_Criteria_Freeze.md](handoff/TRACK_A_Criteria_Freeze.md)). Formal row 1 applies to the frozen SNC candidate (SNC O-5 UNSUPPORTED, cody chose to keep the rules); the four competitor arms and the O-1 to O-4 diagnostic are built under P-A, with checker adequacy before counted runs, within 12 agent-days and 30 VM hours.
- **Agent-SNC v0.1 architecture (design input, not authorized):**
  cody's synthesis of Agent-SNC (agents as durable state; events move
  execution, documents move knowledge; WorkOrders, channels, the Event
  Fabric, no-lost-wakeup waits, activation leases; Rust direction; ACB
  migration) is filed verbatim in
  [handoff/AGENT_SNC_ARCHITECTURE_V0_1.md](handoff/AGENT_SNC_ARCHITECTURE_V0_1.md).
  It says itself that it is "design input, not uncontrolled
  implementation authorization"; it starts no Agent-SNC or Rust work.
- **SNC-ADR-RUST-001, Rust-native production architecture (accepted 2026-11-15):**
  [adr/SNC-ADR-RUST-001.md](adr/SNC-ADR-RUST-001.md). Production SNC is to be designed natively in
  Rust, with this C++ system as the independently maintained behavioral reference (parallel development,
  differential testing; the specification is authoritative). It begins only after the architecture
  stabilization and a Rust readiness review, so it starts no Rust work now; C++ work continues only for
  architectural validation, correctness fixes and reference maintenance.
- **State-native computing lineage (research, not authorized):**
  [STATE_NATIVE_COMPUTING_LINEAGE.md](STATE_NATIVE_COMPUTING_LINEAGE.md)
  records prior art and frames the minimal durable state-machine contract
  (DSM-1..DSM-10) as hypotheses. It authorizes no branching, replay or DSM
  implementation.
- **Evidence rules:** every benchmark host has a manifest in
  [bench/manifests/](../bench/manifests/README.md); raw results go under
  `bench/results/<campaign>/` with the exact configuration and commit
  SHA. Numbers from this project's 4-vCPU development VM are regression
  checks only.

## Handoff §24 steps

| Step | State | Where |
| --- | --- | --- |
| 1. Development Linux | Done: Ubuntu 24.04, GCC 13, CMake | `CMakeLists.txt` |
| 2. Runtime abstraction | Done: native backend, plus a Seastar backend behind the same interface (`-DSNC_SEASTAR=ON`). Seastar is 0.45-0.92x of native in memory; native stays ([SEASTAR.md](SEASTAR.md)) | `include/snc/sri.h`, `src/native/runtime.cpp`, `src/seastar/runtime.cc` |
| 3. Dedicated per-core workers | Done: pinned threads, run-to-completion loop, eventfd idle | `src/native/runtime.cpp` |
| 4. Stable ObjectID | Done | `include/snc/object_id.h` |
| 5. In-memory object directory | Done: slot map + per-shard local map | `include/snc/slot_map.h`, `include/snc/local_map.h` |
| 6. Shard ownership | Done | `src/core/shard.cpp` |
| 7. `execute(ObjectID, op)` | Done: two-phase validate/apply, create, delete | `src/core/shard.cpp`, `include/snc/snc.h` |
| 8. Cross-shard dispatch | Done: 128-byte `Msg`, SPSC ring mesh, external buffers, `BUF_RETURN` | `include/snc/msg.h`, `src/core/shard.cpp` |
| 9. Secondary index | Done: shard-local `Account.email`, broadcast lookup, durable-only results | `src/core/shard.cpp`, `include/snc/registry.h` |
| 10. WAL/persistence | Done: per-shard streams, after-images, group commit over io_uring, durable acks | `include/snc/wal_format.h`, `src/core/storage.cpp` |
| 11. Checkpoint/recovery | Done: fuzzy per-shard checkpoint, A/B superblock, replay, remap on shard-count change | `src/core/engine.cpp`, `src/core/shard.cpp` |
| 12. Locality benchmarks | Done: SNC vs a thread-pool baseline, in memory and durable; report in `docs/BENCHMARKS.md` | `bench/`, `docs/BENCHMARKS.md` |

## After v0.1

| Step | State | Where |
| --- | --- | --- |
| Object lookup cost | Done: local map entries carry their hash; batch prefetch on socket and ring ingress (`snc::prefetch`). Measured against a baseline with the same map and prefetch: SNC leads when ops reach the owner and durable, trails on cross-core ops in process. Ring messages are one cache line | `include/snc/local_map.h`, `src/core/shard.cpp`, [PREFETCH.md](PREFETCH.md) |
| Durable tail latency | Done: shards yield every 50 µs while disk I/O is in flight so io_uring workers can complete WAL writes (`RuntimeConfig::io_yield_us`) | `src/native/runtime.cpp`, [ROUTING.md](ROUTING.md#durable-p99-the-cause) |
| Hot-key (Zipf) workloads | Done: `--zipf THETA` in all benchmarks; SNC overtakes the baseline at high skew (θ 1.5), and over TCP at θ 0.99 too; leads durable at every skew | `bench/zipf.h`, [SKEW.md](SKEW.md) |
| Comparison with a conventional stack | Done: same workload on PostgreSQL 16 and Redis 7, same cores; SNC about 10× Redis and 35-50× PostgreSQL | `bench/conventional/`, [CONVENTIONAL.md](CONVENTIONAL.md) |
| Two-object ops (transfers) | Done: durable follow-ups (`OpCtx::emit`, `resume`) across shards, one op with an atomic WAL group (`OpCtx::local`) within a shard; `create_near` places related objects in one slot; conserved across restart, remap, torn groups and SIGKILL. Random pairs: 1.7x slower than the locked baseline in memory, within 10% durable; all pairs on one shard: 1.5x faster in memory, tied durable. 7-9x Redis, 15-35x PostgreSQL | [TRANSFERS.md](TRANSFERS.md) |
| Cross-core handoff | Done: inline ID hash, messages written in place in the ring, one fence per loop, batched requests (`MULTI_REQ`, 0.5 messages per remote op). In process 100% remote at depth 32: 0.60x -> 0.82x the baseline; at depth 512: 1.20x | [CROSSCORE.md](CROSSCORE.md) |
| Huge pages (handoff §10, "Later" list) | Done: `RuntimeConfig::pages` puts each shard's local map and object heap (a mimalloc arena) on THP or reserved HugeTLB pages, the rest of the process on 4 KiB. 3-10% in memory; the baseline gains as much from system-wide THP, so the gaps between them barely move. Default stays 4 KiB | `include/snc/pages.h`, [HUGEPAGES.md](HUGEPAGES.md) |
| Replication (handoff "Later" list) | Done (v1): one primary ships each shard's WAL to a standby's shard over TCP; sync by default (durable acks wait for the standby's fsync), degrading to async after a timeout; catch-up from memory; manual promotion. Round 2: a new standby seeds from the primary's checkpoint over the network and catches up from its WAL files (about 5 s for 1M accounts when idle); divergence after a primary crash is detected. Round 3: a standby is promoted in place (about 50 ms for 1M accounts; it keeps its index live) and the old primary is fenced by term; catch-up from WAL files can be rate-limited; `snc_witness` fails over automatically (about 0.5 s, mostly detection) without losing acknowledged writes in sync mode (an async pair does lose the writes acked during the lag: `test_async_failover`, [EVIDENCE.md](EVIDENCE.md) section 12), and can run as three or five witnesses that decide by Paxos, so failover survives a minority of them down; a standby can serve reads under leases from its primary (1.1M reads/s on one core, every acknowledged write visible); clients fail over and resend in-flight writes exactly once ([RETRIES.md](RETRIES.md)). Sync keeps 0.54-0.60x of no-standby throughput on this one-disk loopback VM (0.98-1.05x across real machines, [REAL_MACHINES.md](REAL_MACHINES.md)), about 22x PostgreSQL with sync streaming replication | `src/core/replication.cpp`, [REPLICATION.md](REPLICATION.md) |
| Multiple nodes | A slot map across replication groups (placement epoch 1), each owning a contiguous share of slots; ops on another group's objects are refused (`E_WRONG_NODE`); transfers between groups settle over node links (TCP, no acks; every reconnect re-runs resume hooks), which find each group's primary among its members. Failover inside a group changes no placement. Checked with three groups of two members, one primary SIGKILLed mid-run and its standby promoted: every acknowledged transfer present, money conserved, all settled, other groups kept working, epoch unchanged; a primary left running while its standby is promoted withdraws from the data plane (links closed, clients answered `E_STANDBY`, in-doubt ops `E_FENCED`) and the other groups' links find the new primary; and three single-member groups, one killed and restarted, also with the map from the control plane (witnesses' `placement` machine, `snc_ctl init`, nodes by NodeID, restart from the stored map with the control plane down); misrouted ops get `E_MOVED {epoch, group}`; mint leases in cluster-wide blocks from the control quorum; one witness quorum running an HA machine per group (one group failed over by it, the other group, placement and epoch untouched). Slots move between groups (`snc_ctl move`): durable seal at the source, digest-checked staged copy at the destination, epoch raised only at commit, abort with a linearized unseal; nodes and clients refresh the map on a newer epoch or `E_MOVED`. Crash-tested at every step with each party killed (67 scenarios): never two serving groups, every acknowledged transfer kept, IDs unchanged, all settled | `src/core/node_link.cpp`, [CLUSTER.md](CLUSTER.md), [CONTROL_PLANE.md](CONTROL_PLANE.md), [MIGRATION.md](MIGRATION.md) |
| Real-machine lab | Done (first run, 2026-11-04): three Vultr VPSs (2 vCPU, one datacentre, RTT ~0.34 ms) ran P0-P6 and a 20-minute soak. Sync replication costs ~1.0x across machines (0.54-0.60x on loopback); kill/stop fail over in ~1.5 s, a silent partition in ~7.7-8.5 s (cause of the difference not yet attributed); slot moves keep a 0.1-0.2 s `E_MIGRATING` window; the largest slot (about 31K objects, reported as 100K because of a `snc_load` bug, since fixed; a real 100K slot moved in 57 s on loopback, where the move also caused a false failover of the destination: EVIDENCE section 12) moved in 11.3 s at `--chunk 256` but failed at `--chunk 8` (needs the chunked stream). The partition test found a double apply (resend refused `E_OVERLOADED` before its session was checked), fixed in PR #28 with a test that fails without it; 24 of 24 partition rounds on fresh hosts then passed (corroborating, not proof). Fresh hosts: `bench/lab/vultr_setup.sh` | `bench/lab/`, `bench/snc_load.cpp`, `bench/results/lab-20261104/`, [REAL_MACHINES.md](REAL_MACHINES.md), [EVIDENCE.md](EVIDENCE.md) |
| ScyllaDB comparison (handoff §14) | Done: about 50K ops/s with counter deposits, 10K with LWT, on the same 2 cores; SNC is about 50x and 20x that | [CONVENTIONAL.md](CONVENTIONAL.md) |
| Request routing to the owning shard | Done: per-shard TCP listeners, wire protocol v0, owner-aware client, owner-local minting for creates; measured against the baseline behind the same front end | `src/net/`, `include/snc/wire.h`, `tools/snc_server.cpp`, [ROUTING.md](ROUTING.md) |

## Known deviations from the spec

- **Recovery after a remap routes records on the control thread.** With an
  unchanged slot map, every shard reads its own checkpoint part and WAL
  stream in parallel. After a shard-count change (or before the first
  checkpoint exists) records are read on the control thread and routed to
  their new owners; a checkpoint follows, so this happens once per remap.
- **Recovery reads the whole segment that holds the checkpoint's start
  LSN**, CRC-checking records it then skips. There is no seek index.
- **Segments are allocated ahead, not zeroed ahead.** A preparer thread
  keeps one `fallocate`d, synced spare per stream. At rollover the shard
  writes and syncs the header, renames the spare into place and syncs the
  directory before any record (HeaderFirst, AFR-D-02 slice 1, #572).
- **A hole inside a segment ends it, unless a later frame proves it was
  acknowledged.** Each flush opens and closes with a frame (format 2,
  #577). A frame after the first invalid or out-of-sequence record whose
  flush starts above it stops recovery; otherwise the rest is an
  unacknowledged tail. Damage in or loss of the newest flush leaves no
  later frame and is still read as a tail (AFR-R-01 residual). A gap
  *between* segments still stops recovery (C4).
- **Creates always wait for durability**, whatever `ExecOptions` says, so a
  new ID is never handed out before its record is on disk.
- **New registry types are accepted** at recovery even when the manifest's
  type catalog does not list them; only types that disappeared or changed
  schema stop recovery.
- **Local map growth rehashes in one step**, not incrementally. Engine
  pre-sizes maps from `expected_objects` to keep rehash out of runs.
- **Handler time budget** (20 µs, spec section 5) is not measured yet.
- **`BUF_RETURN` is sent per buffer**, not batched.
- **Ring stats are read racily while running** (benchmark only); they are
  exact after `stop()`.

## How durability is tested

- `test_system_objects` (AFR-R-40): system objects (Session, SlotState) are
  the runtime's; a client DELETE is refused and INDEX of a system index
  answers `E_BAD_ARGS`, so a resend stays exactly-once (also across a sync
  failover) and a moved slot stays served, or stays sealed mid-move, across
  a restart. `OpCtx::local` of a system type aborts (`test_transfer`).
- `test_persistence`: create, deposit, re-key email, delete; clean restart
  from the WAL alone; checkpoint then more writes; restart with 3 shards
  (slot remap, orphan stream folded into a forced checkpoint) and back to 4;
  a garbage block written after the last record of a segment (torn tail).
  Every phase checks every object's version and balance and samples the
  email index from all shards. Also checks that IDs minted after a restart
  use fresh leases (C12) and that a missing superblock without `init` is
  refused (C13).
- `test_crash`: a child process creates accounts and deposits into them,
  reporting each acknowledged result to the parent, which kills it with
  SIGKILL at a different point each round (4 rounds on one directory).
  A fresh process recovers and checks that every acknowledged version
  survived and that every account's balance matches its version. A process
  kill does not tear writes the kernel already accepted, so torn tails are
  covered by `test_persistence`, not here; power loss is not tested.
- `test_net`: the TCP front end in memory and durable: topology, creates
  that stay on their entry shard, requests to the owner and forwarded
  requests (flagged), reads, unknown targets and ops, a client that
  disconnects with 2,000 requests in flight, and a malformed frame.
- All 16 ctest tests pass in the RelWithDebInfo build (2026-11-04).
- Sanitizers (2026-11-04, Debug): ASan+UBSan 16/16, with 0 reports from
  server child processes of the Python suites; TSan 16/16 after fixing a
  data race in `test_cluster`'s own acknowledgement counter (a test
  defect). Details: [STABILIZATION_REPORT.md](STABILIZATION_REPORT.md),
  "Sanitizer baseline".
- Contracts, what each is checked by, and what is still uncertain
  (retry contract, acknowledgement stages, failure detection):
  [EVIDENCE.md](EVIDENCE.md).
- Core stabilization (2026-11-04, characterization only, no behavior
  change): [CORE_CONTRACTS.md](CORE_CONTRACTS.md) (draft contracts),
  [FAILURE_MODEL.md](FAILURE_MODEL.md), [INTERACTION_MATRIX.md](INTERACTION_MATRIX.md),
  [TRACING.md](TRACING.md) (`SNC_TRACE=1` stopgap tracing, proposed
  rings), [STABILIZATION_REPORT.md](STABILIZATION_REPORT.md) (the 100K
  false failover explained, resource inventory, Baseline 0.2 criteria).
- HA health decoupled from shard work (2026-11-04, option B):
  [HEALTH_DECOUPLING.md](HEALTH_DECOUPLING.md) section 10. Witnesses
  poll `HEALTH`, answered without waiting on shard threads; a busy shard
  no longer causes a failover (`tests/test_health.py`; the 100K move ran
  with no promotion). Shard stall is reported, never acted on: a shard
  wedged forever is not failed over (accepted until work is bounded).
  Effective only when every witness of a group polls `HEALTH`.
- Bounded/resumable migration staging (2026-11-04, **design accepted with
  modifications, not built**): [MIGRATION_STAGING.md](MIGRATION_STAGING.md).
  The final stage of a big slot still holds the destination shard for
  seconds (4.8 s at 100K objects).
- Fail-closed migration serving, D1/D7 (2026-11-04, **implemented and
  approved**): [MIGRATION_FAIL_CLOSED.md](MIGRATION_FAIL_CLOSED.md)
  section 20. Before it (reproduced: `bench/results/failclosed-20261104/`),
  a lossy promotion (async, admin `PROMOTE`, or restarting a standby's
  directory as a primary) let a moved slot be served from a partial or
  stale copy, and a source that lost its seal serve and lose writes. Now,
  with placement v2 (`--placement-v2`), a slot serves only with local
  proof of the move that last gave it to the group; promotion and a
  former standby's start re-seal before serving (`DIR/role`); the commit
  waits for the source group. Not covered: a second primary the driver
  cannot reach (R08), slots moved under v1 until backfilled; an unproven
  slot stays unavailable (no repair yet).
- Reference architecture research lane (2026-11-04, **program added, no
  review started**): [research/README.md](research/README.md). Styx,
  Restate, Orleans, SpacetimeDB and DBOS, compared mechanism by mechanism
  against SNC's contracts; runs alongside Core work and changes nothing by
  itself.
- S1 bounded destination staging (2026-11-04, **approved** after the
  review of PR #44): [MIGRATION_STAGING.md](MIGRATION_STAGING.md) section 18. Every
  STAGE (final and copy ahead) and its reply report run on B's shard as a
  chain of bounded units with guards between them (fence, token,
  placement, mutation, rehash), a durability window, and a driver resend
  instead of HAVE/EXPORT loops; `--move-units off` is the one-task
  rollback. At 100K objects:
  - **the longest non-preemptible unit falls from 2979 ms to 3.8 ms**;
  - STATUS max during the final falls from 2986 ms to 16 ms;
  - foreground deposit max falls from 1.6 s to 32 ms.

  The costs are the total move (+45%) and the client-visible `E_MIGRATING`
  window (+37% shared email, +10% unique). The shared-email index costs
  about 0.2 ms per put: per object, within the unit bound, a separate
  primitive. Tests: `test_stage_chain`, `test_s1` (S1-1..S1-18). Raw
  results: `bench/results/s1-20261104/`.
- Legacy role upgrade hardening (2026-11-04, **approved** after the review
  of PR #41): [LEGACY_ROLE.md](LEGACY_ROLE.md). A data
  directory from before role files no longer starts as a primary by
  default: it is a standby (`--standby`) or is adopted once
  (`--adopt-role primary`), refused if a group member serves, is silent or
  is at a newer term, and started through the barrier.

## Benchmark numbers

Routing over TCP, and the cause of the durable p99 gap, are in
[ROUTING.md](ROUTING.md). See [BENCHMARKS.md](BENCHMARKS.md) for the step 12 comparison against a
conventional thread-pool baseline, including durable throughput, latency,
memory and restart time.
