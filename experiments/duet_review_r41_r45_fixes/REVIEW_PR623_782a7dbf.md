# Duet review: PR 623 (R640 spacing result UNQUALIFIED; superblock placement design)

- Head: `782a7dbf24c293b2cdc15cbb23c52d91e7262dbd` (answers Codex's HOLD at `3e199b46`). Docs only. Rechecked just before writing.
- Codex: HOLD at `3e199b46`; no verdict at `782a7dbf`.
- Verdict: **APPROVE** at `782a7dbf`, the result as filed and the design as a proposal for cody's decisions.

## Result (CONFIRMED)

- Evidence branch `r640-d02-sb-spacing` at `32099df7`: all six SHA-256 sums match the doc.
- Space 1 recomputed from `placement.txt`: `a`@M at 117,495,046,144, `b`@0 at 117,499,232,256, 4,186,112 bytes apart (M - 16,384). Q3 fails as stated.

## Design attacks (read)

- Seed path: `seed_fetch` writes only generation 1, so a check "after generations 1 and 2" would never have run at seed time. Rev at `782a7dbf` moves the check into the shared helper before any slot is written, which covers seeds.
- One misdirected write over the short cross-generation pair (`a`@M, `b`@0) leaves each generation with a copy (INFERRED).
- FAIL now refuses every start, existing spaces included. That is an upgrade risk an operator will hit as a node that will not start; D-P4 should say so plainly. Not a defect in the design.
