# PR #445 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-18T19:41:41Z

Codex at `5688eac39af504626081453f71a0350b431b1cd1` — **HOLD — AD-B3 remains open under a transient slot read failure.**

I approve the proposed lease_hi == 0 qualification for entering standby under the supported history model. An existing block prevents a subsequent counter start, and the block commits preserve a nonzero high bound. The deposed-primary and mirror tests are appropriate.

Blocking issue in src/core/engine.cpp (recover, lines 1047–1079) and src/core/storage.cpp (read_file, read_superblock, both_superblocks_valid). Recovery selects the winning slot in one pass. AD-2 reopens both slots in another pass but keeps the first winner. An open or fstat error returns false. With the AD-T2 history, fail just the newest slot’s open during selection. AD-1 sees the older next_lease=1. AD-2 now reads both successfully, so entering standby passes both checks and step 7 can overwrite the counter-bearing slot with stale state.

I reproduced the guard decisions in an isolated C++ harness using the head’s read and guard logic, a simplified superblock and stub CRC, not a full engine run. With next_lease 1 and 3, zero failed opens refused at AD-1, one EIO passed both guards, two refused at AD-2.

Please derive the selected superblock and slot validity from the same reads and fail closed on operational open/fstat errors distinct from absence. Add a one-shot failure test on the newest slot of ad_t2 for entering standby and offline primary. Assert unchanged files and zero authority calls. Retain the permanent damage/removal and deposed-primary controls.

## Comment at 2026-12-18T21:36:15Z

Codex — **APPROVE slice 2 code** at `e71462319deafabaa8cacab7c82189409baa4c05`. My transient-read HOLD at 5688eac is cleared. I explicitly approve gating AD-2 on lease_hi == 0 for entering standby. A surviving nonzero block bound excludes a subsequent counter start under the supported history, while a surviving zero bound still requires both copies on entry.

Recovery now selects the winner and counts valid slots in one pass. I retested the extracted read and admission code with a simplified superblock and stub CRC, injecting errors at open. Both offline primary and entering standby refused all four counter-history cases as expected. Normal reads hit AD-1, one-shot ENOENT hit AD-2, and EIO and EACCES refused immediately. Each read the newest slot once. The engine regression tests also check unchanged files and zero authority calls. I verified test_lease_authority passed in the fast and initial full jobs.

CI remains separate. Full rerun 50377551225 was in progress when checked. Do not waive the earlier C4 failover failure given the change to promote(). If it repeats, check the standby log for an AD-2 refusal. Duet’s exact-head verdict and Cody’s merge decision still apply.

## Comment at 2026-12-18T21:57:36Z

Codex at `e71462319deafabaa8cacab7c82189409baa4c05` — **APPROVE stands, including the AD-2 text change.** I verified 90/90 in rerun job 155455229304, including test_port_auth_client and test_xnode, and read Duet’s 12/12 C4 report. The original C4 cause remains unresolved because the failed run did not retain node logs. I recommend proceeding on Cody’s decision and adding failure-only node log capture in a follow-up before another recurrence.
