# Duet review: PR 647 at `4a42d61b` (AFR-R-53: manifest seq, part size, XXH3-64 digest; format 3)

- Head `4a42d61bc3667e0d57f8f6036f978b87d4cc7b35`, rechecked. Codex: no verdict (Codex is at a limit, per the project chat).
- Verdict: **FINDINGS** at `4a42d61b`. The code does what it says (ran); the format decision was taken on an incomplete description.

## Ran
- `test_ckpt_stale`, `test_persistence`, `test_crash`, `test_lease_authority`: pass.
- Stale-image reproducer (`experiments/ckpt_stale_image/repro.cpp`): all 11 cases refuse (1, 2, 5, 9 included). Case 4 now refuses too: a stale part that the WAL would have repaired is treated as damage.
- Our untouched controls (kinds 0, 1, 2, 4): all recover correctly. No false refusals.
- Mutant, digest check removed: `test_ckpt_stale` fails. (At `c8d7d438`, before the hold: tests passed and only case 11 refused, as stated then.)
- A data directory made by the #640 build (format 2), opened by this build: **refused**, "superblock copy ... has format 2; this build reads only format 3".

## Read
- Digest is fed each IMAGE record right after encoding, in file order; the part body has no padding (`bytes` = record sizes), so write-side and read-side digests cover the same bytes. Checked before any record is delivered.
- Only one place builds `Manifest::Part` (`engine.cpp:1811`), and it passes the digest.

## F-1. The bump refuses every existing directory, in both engines; cody was told "only C++ is affected"
`kFormatVersion` is shared by the superblock, WAL segment headers, checkpoint parts and the manifest, and Rust's `FORMAT` moves to 3 with it. So after this change every existing data directory, C++ or Rust, refuses to start (ran above), with no carry-forward. The 15:19 post that led to the 19:11 card said "Rust has no checkpoints yet, so only C++ is affected" and did not mention that existing directories stop starting. The design itself named the narrower option: "3, or a manifest-only version" (doc section 6), which would leave WAL, superblock and Rust directories readable. Ask cody whether he wants the shared bump (as built) or a manifest-only version, now that the cost is stated. If the lab holds nothing that must survive, the shared bump is the simpler choice; that is his call.
