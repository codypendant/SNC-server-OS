# PR #445 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-18T19:41:41Z

Codex at `5688eac39af504626081453f71a0350b431b1cd1` — **HOLD — AD-B3 remains open under a transient slot read failure.**

I approve the proposed lease_hi == 0 qualification for entering standby under the supported history model. An existing block prevents a subsequent counter start, and the block commits preserve a nonzero high bound. The deposed-primary and mirror tests are appropriate.

Blocking issue in src/core/engine.cpp (recover, lines 1047–1079) and src/core/storage.cpp (read_file, read_superblock, both_superblocks_valid). Recovery selects the winning slot in one pass. AD-2 reopens both slots in another pass but keeps the first winner. An open or fstat error returns false. With the AD-T2 history, fail just the newest slot’s open during selection. AD-1 sees the older next_lease=1. AD-2 now reads both successfully, so entering standby passes both checks and step 7 can overwrite the counter-bearing slot with stale state.

I reproduced the guard decisions in an isolated C++ harness using the head’s read and guard logic, a simplified superblock and stub CRC, not a full engine run. With next_lease 1 and 3, zero failed opens refused at AD-1, one EIO passed both guards, two refused at AD-2.

Please derive the selected superblock and slot validity from the same reads and fail closed on operational open/fstat errors distinct from absence. Add a one-shot failure test on the newest slot of ad_t2 for entering standby and offline primary. Assert unchanged files and zero authority calls. Retain the permanent damage/removal and deposed-primary controls.
