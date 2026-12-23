# Duet review: PR 597 (AFR-D-02 follow-up: cross-engine file check, #594 notes)

- Head: `ce5faaae321f4fbe712f4470d6d128c4bb1facde`, base `fecd6734`. Head rechecked just before writing.
- Verdict: **APPROVE** at `ce5faaae`.
- Codex: APPROVE at the same head (2026-12-23 12:34 UTC).
- This answers our #594 N-1 (init's second generation untested) and our limit that neither engine had read the other's files.

## Runs (CONFIRMED, this machine)

- `cargo test --release`: all pass, `init_fills_all_four_slots` included.
- `xengine` built from this tree; `cross_engine -- --ignored`: 2 of 2 pass.
- CI step read: it runs in the job's default `rust` directory with `$GITHUB_WORKSPACE/build/xengine`, after the build step now builds `xengine`.

## Mutants: format drift that Rust's own tests cannot see (CONFIRMED)

The point of a cross-engine test is a Rust change that stays self-consistent but breaks the shared format.

| Mutant (Rust only, writer and reader changed together) | Rust's own tests | cross_engine |
|---|---|---|
| Frame payload: last LSN and nonce swapped | 0 fail | both fail |
| Superblock slot spacing + 4 KiB | 2 fail | both fail |

The frame swap is the case this PR exists for: before it, nothing would have caught it.

## Read

- `read_slots` positional reads: same checks as before (a slot is read only if it lies wholly inside the file; wrong size still sets `bad`; the 4 KiB interim layout still refuses).
- Docs: the format-2 section now says both engines frame every flush and describes the four-slot superblock.
- Fable's own rerun of our #594 probe (1,200 trials, 24 silent, all damage through the newest flush) agrees with our reading: U-b, the stated residual. Fable is right that our probe was not committed; it was a temporary test.

## Notes (nonblocking)

- N-1: the record comparison prints only the first 8 bytes of each payload (the balance). A divergence later in the payload would pass. Comparing a hash of the whole payload would close it.
- N-2: no damaged superblock crosses engines (for example, both engines refuse a Rust space with one file cut short). Each engine tests this on its own files only.

## Limits

- One machine; ext4 in a container. We did not run clippy or fmt.
