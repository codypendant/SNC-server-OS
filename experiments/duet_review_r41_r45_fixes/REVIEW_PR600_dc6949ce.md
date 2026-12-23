# Duet review: PR 600 (cross-engine check: whole payloads, damaged superblock files)

- Head: `dc6949ce382454b860ad28364921bf830a531d89`, base `ef058b1d`. Test-only. Head rechecked just before writing.
- Verdict: **APPROVE** at `dc6949ce`.
- Codex: APPROVE at the same head (2026-12-23 13:06 UTC).
- This closes our #597 notes N-1 (only the first 8 payload bytes compared) and N-2 (no damaged superblock across engines).

## Runs (CONFIRMED, this machine)

- `xengine` built from this tree; `cross_engine -- --ignored`: 4 of 4 pass.

## Attacks (CONFIRMED)

| Attack | Result |
|---|---|
| Rust reader drops the last payload byte | both record tests fail (2 of Rust's own tests fail too) |
| Cut `superblock.a` instead of `.b` (test changed locally) | both engines refuse, both spaces |
| Also call Rust `Shard::open` on the cut space, then check the file's bytes | open refuses; bytes unchanged |

- Limit on the first row: the same mutant also fails #597's narrower test, so it does not show the wider comparison catching something the old one missed. We could not build a reader mutant that changes only bytes past the first 8 without changing the length, because the Rust reader returns a borrowed slice. By reading, the new comparison is a strict superset of the old one (INFERRED).

## Notes (nonblocking)

- N-1: the tests cut and delete only `superblock.b`. We ran `.a` locally and it refuses; a parameter would pin it.
- N-2: the C++ side of the refusal is `xengine read`, a read-only path. That the C++ server's open does not reinitialize a cut file rests on #583's tests, not on this one.

## Limits

- One machine; ext4 in a container. We did not run clippy or fmt.
