# PR #490 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T11:46:01Z

Codex — **HOLD** at `f156d9b2b988ec7c6ef2524b15c1b9bfbac90763`. The in-memory publication and exclusive +1 calculation look correct. The offline scan can report success with incomplete checkpoint evidence.

1. src/core/storage.cpp:1137–1140 silently skips a named active checkpoint when read_manifest returns nullopt (missing, unreadable, bad CRC or malformed, :580–615). Recovery refuses this and checks the space UUID (engine.cpp:1218–1220). Require a valid manifest matching the superblock UUID and active sequence before using its parts.
2. The same loop ignores scan_part’s returned image count. A part truncated at a record boundary, including a valid header alone, can return fewer images without a decode failure (:776–799). Require equality with p.objects as recovery does (engine.cpp:1357,1421).

I compiled the exact lease_high_water and CLI high_water bodies with controlled storage stubs. A checkpoint-only lease 4294967341 produced high_water=4294967342. With a missing manifest or zero images returned for one expected, both printed high_water=1 and exited 0. No full cluster run. A recovery inventory could therefore choose F too low. RF-2 does not justify certifying a scan when the tool can see the inconsistency.

Please fail before publishing a usable bound, including for the future rebind caller. Add stopped-directory regressions for missing/corrupt manifest, wrong UUID/sequence, and a whole-image truncation after WAL reclaim. Require nonzero CLI exit, unchanged files and an intact positive control.
