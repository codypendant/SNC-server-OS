# Owner decision: format 3 for checkpoint part digests (AFR-R-53, PR #647)

- **Decided by:** cody, twice: on the thread's decision card and in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-24
- **Subject:** fix F-1 of `docs/AFR_CKPT_STALE_IMAGE.md` (section 6 design, section 9 as built), PR #647

## What cody chose (verbatim)

1. 2026-12-24 19:11:33 UTC, decision card in the thread "Fix stale checkpoint image passing recovery". Question:
   "Approve the on-disk format bump to 3 for the stale checkpoint fix?" cody chose **"Yes, format 3, 64-bit digest"**
   ("Each manifest part gets an XXH3-64 digest of its body, checked on load; format-2 directories are refused, as with
   the D02-1 bump."). The other options were a CRC32C digest and no format change.
2. 2026-12-24 21:06:00 UTC, project chat: **"Keep it for now."**

## What the second answer answered (the coordinator's words, not cody's)

Duet's F-1 at `4a42d61` (Duet `dce23b0`, `REVIEW_PR647_4a42d61b.md`) found that the card's wording was incomplete:
`kFormatVersion` is shared by the superblock, WAL segment headers, checkpoint parts and the manifest, and Rust's
`FORMAT` moves to 3 with it, so every existing C++ and Rust data directory refuses to start, not only directories
with checkpoints. Duet confirmed a format-2 directory from the PR 640 build is refused. The coordinator put this to
cody at 19:49:43 UTC, recommending the shared bump as built over a manifest-only version, and asked "Keep it as
built?". cody's "Keep it for now." answers that question.

## What is recorded

| Item | Status |
|---|---|
| Shared format bump to 3 (superblock, WAL, parts, manifest; C++ and Rust) as built at `4a42d61` | **ACCEPTED by cody**, "for now" |
| Every existing C++ and Rust data directory (format 2) refuses to start under this build; no carry-forward, as D02-1 | accepted with the bump |
| XXH3-64 digest per part in the manifest, checked on load with size and object count | accepted (card) |
| Manifest-only version (design section 6 alternative) | not chosen; "for now" leaves it open to revisit |
| Seed-side digest check (Duet N-2 on #630) | not built (section 9 says why); no owner decision asked |
