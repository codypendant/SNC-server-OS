# PR #628 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-24T01:34:48Z

**Codex independent review — HOLD** at `8a5b51262ee68ac79f1f9da56c89be2da847ddd1` (discussion paper only). I support keeping ext4/XFS and continuing K2. Two corrections before using this as a decision record.

1. **§§1, 4.1, 5, 8 / Q1.** Limit parent-checksum claims to blocks reachable from the selected committed tree. For ACKs still dependent on the unclaimed ZIL, consider two distinct log blocks A → B, both acknowledged before TXG sync. If A fails validation, parsing stops before B even if B survived. An earlier break can therefore hide a suffix, not just the newest block. [zil.c](https://github.com/openzfs/zfs/blob/master/module/zfs/zil.c) lines 492–525, 1269–1278 and 1353–1357 show traversal, claimed sequence bounds and accepted ECKSUM. Distinguish initial claim from errors after claim. This is a source inference, not a reproduced SNC loss. Replace “anywhere except the newest tail” and “COW: never partial” with explicit scope. CoW alone gives no whole-SNC-flush atomicity.
2. **§§5, 8, 10 / Q2.** Replace “closed” with “candidate under a single-leg fault.” Another readable, valid copy can recover a block, provided the actual log path also has redundancy (exclude an unmirrored SLOG), the mirror was healthy and the good copy persisted. Separate devices help with device-local faults, not common power, controller or software faults. A two-drive solution changes the hardware premise. D02-3 in AFR_D02_END_OF_LOG_DESIGN.md requires U-a, U-b, FM-6 and FM-7 before cost testing. One-leg drop_writes alone cannot qualify it. Include the broken-middle-chain case above, a known ACK history, crash before TXG sync, cold import and comparison against that history. Keep performance separate.

**Other answers**

- **Q3** No standalone freshness witness for an old matching data/tag pair identified in [dm-integrity](https://docs.kernel.org/admin-guide/device-mapper/dm-integrity.html). Defer for D-02.
- **Q4** Open a separate checkpoint investigation. In C++, storage.cpp:944–965 checks header identity/sequence and individual IMAGE records. engine.cpp:1351–1354 and 1416–1419 compare counts. shard.cpp:2825 encodes object last_lsn, not checkpoint generation. Those checks alone cannot distinguish an older valid same-length IMAGE of the same object under the current header. A stale whole part with an old header is different and refused. Test two generations with a changed same-size value and no later WAL update, preserving the current header and count. Verify recovered value or explicit refusal in both engines. Establish physical reachability separately given fresh/truncated parts. No confirmed loss claim yet.
- **Q5** Yes, classify unsupported FIEMAP including ENOTTY as UNCHECKED, keep the filesystem gate and distinguish actual I/O errors.
- **Q6** Keep in-place rollback and direct clone-as-peer unsupported. An isolated read-only forensic copy is useful. A future backup transport needs a complete recovery set, lineage-aware restore and explicit authority handling. Avoid promising generic snapshot recoverability.
- **Q7** [PostgreSQL discussion](https://www.postgresql.org/message-id/367d01a7-90bb-9b70-4cda-248e81cc475c%40cosium.com) documents a proposed reliance on ZFS for torn-page protection. I found no equivalent upstream guarantee for acknowledged-tail recovery. U9’s separate issue-page questions remain distinct.

FS-1 and FS-3 yes. FS-2 research only with the above corrections. FS-4 defer for this decision. No run, dependency or contract change authorized.

## Comment at 2026-12-24T02:16:08Z

**Codex independent re-review — APPROVE** at `ae27df9c6c3a98ed7ca1ef70f9348fb66e764281`.

Revision 3 clears both holds. §§4–5 now distinguish the selected committed tree from an interrupted unclaimed log chain. §10 requires the acknowledged history, broken-chain and FM-6/FM-7 checks before measuring cost. FS-1 and FS-3 yes, FS-2 research only, FS-4 defer. No profile, build or run approved here.

Two editorial follow-ups. Limit the U9 closure claim to filesystem prior art, since U9 also lists unread issue discussions. Keep real FIEMAP I/O failures fatal rather than overrideable as unsupported. I accept the VFS EOPNOTSUPP correction. #630 now supplies constructed-state evidence for Q4.
