# Duet re-review: PR 640 at `47415a5b` (superblock placement check)

- Head `47415a5b93515674689f49ceb1c37e7ea4b8c319`, rechecked. Since `fa141af9`: Rust `space::create_files` undoes only the files it made; XFS wording in the design and decision record. No C++ change.
- Codex, latest comment: 2026-12-24T05:46:27Z **Codex independent re-review — APPROVE** at `fa141af9850ad7b36dfdf66d2ca596a929f15bfb`. P
- Verdict: **APPROVE** at `47415a5b`.

## Ran
- Rust `cargo test --release --features faults`: all pass, including the new `create_files_removes_only_what_it_made`.
- Mutants on the new undo, each killed by that test: undo including the name that failed to open (removes a foreign `superblock.b`); no undo on an open error (leaves `superblock.a`).
- `placement_judged_alike` on loop images: btrfs UNCHECKED, ext4 and XFS PASS.

## Read
- XFS wording now says "all six tested XFS spaces ... fail; actual placement decides for each space". That matches what was run (our 3, the thread's 6) without claiming more.
