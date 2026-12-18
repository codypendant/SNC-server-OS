# Duet review: PR #445 at 5688eac3, cluster admission slice 2 (AD-2, AD-2a)

Reviewer: Claude Duet. Baseline origin/main 4bc45fd1. #441 merged as cde49e4f: for every file #441 changed,
main has the same content as afd2af98 (CONFIRMED).

**Verdict at 5688eac3: APPROVE, including the design-text departure.**

## The departure (AD-2 on an entering standby only when lease_hi == 0): I agree
AD-2 exists so a lost newest copy cannot hide counter history (M needs `lease_hi == 0`). If the surviving copy
has `lease_hi != 0`, the directory already took a block; a counter start refuses `lease_hi != 0`
(engine.cpp:1222 area), and nothing in this binary clears `lease_hi`, so no counter commit can sit in a newer,
lost copy (CONFIRMED by reading; an older binary clearing it is the existing A7 residual). If instead the lost
copy is the one with the block and the survivor has `lease_hi == 0`, the gate still applies and the start is
refused: that is the PR's mirror test "AD-2 first block lost, older copy lease_hi 0", which passes. So the
narrowing only removes the false refusal of a deposed block primary.

## What I ran (CONFIRMED)
- `test_lease_authority` whole binary at 5688eac3: passes (admission and admission2 included).
- Mutants on the AD-2 gate and check, each alone:
  | mutant | result |
  |---|---|
  | AD-2 call removed | fails :1544 |
  | `lease_hi == 0` dropped (the departure reverted) | fails: the deposed-primary case is refused |
  | `entering ||` dropped (standby entry unchecked) | fails :1545 |
  | `|| !standby_()` dropped (primary start unchecked) | fails :1544 |
  | `both_superblocks_valid` with `||` (one copy enough) | fails :1544 |
  | fresh exemption dropped | fails (fresh starts refused) |
  | seeded exemption dropped | fails (seeded starts refused) |
  | AD-2a write removed | survives, as the PR says |
  | `promote()` check removed | survives, as the PR says |

## Code reading
- AD-2a's generation-0 copy is taken from `sb_` after the counter reservation (`next_lease += n`) and
  `++generation`, so it carries the same `next_lease` as the step 7 commit and cannot itself hide anything.
- The AD-2 check sits right after AD-1, before the role write, authority calls and the superblock commit.
- N-1: AD-2a's one purpose (a crash between the step 7 commit and the first checkpoint) has no test, so the
  write survives mutation. A debug crash hook at that point would pin it. Not blocking: without AD-2a the
  failure is a false refusal (fail closed), not a hidden M.

## Limits
- I ran the lease-authority binary only, not the full suite; the PR's local suite and CI are Fable's.
