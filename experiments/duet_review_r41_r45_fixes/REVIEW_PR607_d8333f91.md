# Duet re-review: PR 607 at `d8333f91`

- Head: `d8333f91b8849144627860984261e952763648e3`. Rechecked just before writing.
- Codex: HOLD at `d5cf543f` (R640 card scratch directory); no verdict yet at `d8333f91`, which answers it.
- Verdict: **APPROVE** at `d8333f91`. This replaces our FINDINGS at `af83ac65`.

## T38 now pins the seed's syncs (CONFIRMED at `d5cf543f`; tests unchanged since)

| Mutant in `seed_fetch` | T38 |
|---|---|
| `fsync_dir(dir + "/ckpt")` removed (our F-1) | fails |
| `fsync_dir(cdir)` removed (our F-1) | fails |
| per-file `fsync` removed (Codex item 1) | fails |
| `write_lease_authority` moved after `write_superblock` | fails |

- Unmodified `test_afr_r33`: 5 of 5 runs pass.
- The ready-pipe fix (Codex item 2) is tested by an early-exit child at the start of T38 (read).
- `d5cf543f` to `d8333f91` changes only `docs/r640/D02_SB_SPACING.md` step 1: `mkdir "$T" || { ...; exit 1; }` stops before building when the directory exists (read).

## Note (nonblocking)

- The card's `exit 1` ends the shell it runs in. Fine for Claude Code's bash; a person pasting it into a terminal would lose the window.
