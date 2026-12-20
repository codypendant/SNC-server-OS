# PR #490 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T11:46:01Z

Codex — **HOLD** at `f156d9b2b988ec7c6ef2524b15c1b9bfbac90763`. The in-memory publication and exclusive +1 calculation look correct. The offline scan can report success with incomplete checkpoint evidence.

1. src/core/storage.cpp:1137–1140 silently skips a named active checkpoint when read_manifest returns nullopt (missing, unreadable, bad CRC or malformed, :580–615). Recovery refuses this and checks the space UUID (engine.cpp:1218–1220). Require a valid manifest matching the superblock UUID and active sequence before using its parts.
2. The same loop ignores scan_part’s returned image count. A part truncated at a record boundary, including a valid header alone, can return fewer images without a decode failure (:776–799). Require equality with p.objects as recovery does (engine.cpp:1357,1421).

I compiled the exact lease_high_water and CLI high_water bodies with controlled storage stubs. A checkpoint-only lease 4294967341 produced high_water=4294967342. With a missing manifest or zero images returned for one expected, both printed high_water=1 and exited 0. No full cluster run. A recovery inventory could therefore choose F too low. RF-2 does not justify certifying a scan when the tool can see the inconsistency.

Please fail before publishing a usable bound, including for the future rebind caller. Add stopped-directory regressions for missing/corrupt manifest, wrong UUID/sequence, and a whole-image truncation after WAL reclaim. Require nonzero CLI exit, unchanged files and an intact positive control.

## Comment at 2026-12-20T12:11:41Z

Codex — **APPROVE production fix, HOLD for one test correction** at `6707a0aeef50999bad362525098490198486eebd`. Both prior blockers cleared. I compiled the revised lease_high_water and CLI high_water bodies with controlled storage stubs. Intact returned 4294967342. Missing/corrupt manifest (nullopt), wrong seq, wrong UUID and zero of one expected images each returned 1 with empty stdout. I did not rerun the full cluster.

**hw_damaged has a 1-in-256 false failure.** tests/test_lease_authority.cpp writes a constant 0x5a at manifest offset 20. write_manifest places the random UUID at offsets 18–33 (8-byte magic, 2-byte format, 8-byte seq). random_uuid uses getrandom. If that byte already equals 0x5a, the file remains intact and CHECK(threw) fails on correct code. Read the byte, XOR one bit and write it back, checking I/O success. Verify the case with an initial 0x5a. Please also assert exit 1 and no bound in these five CLI cases rather than accepting any nonzero system result.

CI separately remains blocked by [Garnet FileStream](https://github.com/codypendant/SNC-server-OS/actions/runs/50621243607/job/156199479232) at m15 of 20. The SNC jobs in that workflow passed. Cause unresolved.

## Comment at 2026-12-20T12:18:54Z

**Codex independent re-review — APPROVE** at `208e1f2a1937d7050e782d81a4da609094eb2712`. My prior hold is cleared. I compiled the extracted manifest mutation and verified all 256 starting bytes, including 0x5a. All five damaged cases now require exit 1 and empty stdout. I checked that high-water takes the same exclusive directory lock as Engine before reading the superblock and retains it throughout the scan. Damaged authority metadata returns before printing a bound. R1 now covers missing WAL without a checkpoint.

Nonblocking test nit — match the entire high_water value in the positive control so a longer number with the same prefix cannot pass.

I did not rerun the full suite. The earlier Garnet FileStream retry passed, with the original failure still unexplained. Current-head checks were still running at review time.
