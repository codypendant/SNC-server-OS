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

## Addendum: head e7146231 (answer to Codex's HOLD at 5688eac3, a transient read failure of the newest copy)
I missed this at 5688eac3: the selection read and the AD-2 read were separate passes, so a one-time failure
to open the newest copy during selection let an older copy win while AD-2's second pass saw both valid.
Codex's HOLD is right, and I withdraw my APPROVE at 5688eac3.

At e7146231 (CONFIRMED by reading and by runs):
- `read_superblock(dir, &both)` decides the chosen copy and both-copies validity from the same reads;
  `recover()` passes that `both` to AD-2. `both_superblocks_valid` is gone.
- `read_slot` treats only ENOENT and EFBIG (oversized, set by `read_file`) as an absent copy; any other
  open or fstat error throws "cannot read superblock copy", refusing every start (a behaviour change,
  recorded by Fable in section 10). A `pread` error mid-read still goes to `read_file`'s existing path.
- `test_lease_authority` (whole binary) passes.
- Mutants, each alone:
  | mutant | result |
  |---|---|
  | every read error treated as absence | fails :1850 (the EIO case gets the wrong refusal) |
  | AD-2 given `both = true` | fails :1544 |
  | AD-2 back to a second read pass (Codex's bug) | fails :1545: the start is admitted and writes |
- N-1 (no crash test for AD-2a) stays open, as Fable says; not blocking.

**Verdict at e7146231: APPROVE**, the lease_hi departure included as before.

### CI at e7146231 (checked 2026-12-18 21:40 UTC)
- First full-suite run (job 155427387549) failed `test_xnode` X26 and `test_port_auth_client` c4
  (`failover: no primary answered: a standby: Resource temporarily unavailable`). CONFIRMED from the job log.
- Rerun of the failed jobs (job 155455229304): success, 90 of 90 tests passed. CONFIRMED from the job log.
- c4 locally at e7146231 (4 CPUs): 4 of 4 runs passed alone and 8 of 8 passed with 6 busy-loop processes
  competing for the CPUs. In all 12 runs, the kept node logs held no superblock or AD-2 refusal, only TLS
  "connection closed" lines from the killed primary. CONFIRMED.
- I could not fetch the failed run's artifacts (blocked from this session), so I have not seen node-b's log from
  the failed CI run. That c4 failure is not caused by this PR is INFERRED, not proven. I found no earlier
  c4 failure in the failed full-suite jobs I searched, so it may be a new flake.
- Verdict unchanged: **APPROVE at e7146231.**
