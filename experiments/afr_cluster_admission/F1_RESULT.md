# F-1 (Fable review of AD rev 3): is the own-role laundering path reachable?

Answer: **not reachable** without someone writing the role file by hand. Evidence is below.

Code: origin/main fb4f321 plus the AFR-R-47 commits (they touch only segment-name listing). The engine is unchanged. The experiment is `f1_own_role.cpp` and `run.sh` here, and its output is `output_fb4f321.txt`. The run printed "all expected outcomes held".

## What decides "own role" (FACT-SRC)
A `--standby` start is exempt from AD-2 only when it is not an entering start. The engine defines entering as
`standby_() && role != DirRole::STANDBY` (`engine.cpp:1009`). `read_role` returns STANDBY only for a role file whose
bytes are exactly `standby\n` (`engine.cpp:197`). A missing, damaged or `primary` role file means the start is entering.

`--adopt-role standby` does not help either. It applies only to an untracked legacy directory. On a tracked directory
it is refused with "a recorded role is never overridden" (`engine.cpp:988-993`). FACT-RUN confirms this below.

## A counter run leaves role `primary` before its first acknowledged ID
FACT-SRC: a counter start on a directory last in the standby role has `after_barrier` true (`engine.cpp:1114`).
`recover()` calls `finish_barrier` at `:1413`, which writes role `primary` (`:1515`, with fsync and a directory fsync,
`:201-212`). Only after `recover()` returns does `start()` set `state_->serving = true` (`:759`).

FACT-RUN: in all 8 runs (AD-T2 and AD-T2c, 4 role variants each), the role file read `primary` at the moment the
first create was acknowledged.

## The AD-T2 / AD-T2c directories, each with the newest copy lost (FACT-RUN, today's engine)
In every run, the slots after the counter run were: slot a valid at gen 2 with `next_lease 1`, and slot b valid at
gen 3 with `next_lease 3`. Then the gen 3 copy was damaged or removed. After that, recovery reads `next_lease 1`, so
M is hidden.

| Role file at the `--standby` start | Result | Under AD (emulated) |
|---|---|---|
| left as the counter run left it (`primary`) | entering start | AD-2 applies, one slot is absent or invalid: refused |
| removed | entering start | refused by AD-2 |
| removed, plus `--adopt-role standby` | refused today ("already has role missing") | refused |
| damaged | entering start | refused by AD-2 |

None of these is an own-role start. So step 1 of F-1 cannot happen. Without it, no running standby can reach online
`promote()`. An offline primary start is a first-block start, and AD-2 refuses it directly.

## What remains (stated as a limit, not closed)
- **Hand-written role file.** Someone writes `standby\n` into the role file of a counter-run directory and also loses
  the newest superblock copy. AD-2 then exempts the restart and M stays hidden. This is a person editing the
  directory's metadata files, the same class of action as editing a superblock. The fault model does not cover it.
  Proposed: record it in section 6 with the rollback and restore residuals.
- **The crash window between the gen 3 commit and the role write.** A crash there leaves role `standby` and
  `next_lease 3`, but no ID is acknowledged, because serving starts only after the role write. Laundering that
  directory hides nothing.
- **Fable's standby-checkpoint question.** It applies only to a directory that reached an own-role standby start,
  which needs the role file to read `standby`. A genuine standby passed AD-1 at entry, so it never had counter
  history. Its checkpoint raises `next_lease` to `max_seen + 1`, and `max_seen` is at least 2^32, because every ID it
  receives comes from a block primary.

## Tests to add to section 7 (rev 4 text, not yet in the repo)
- **AD-T2f.** Run AD-T2 and AD-T2c each with the role file left as is, removed, damaged, and removed plus
  `--adopt-role standby`. For each, do a `--standby` start, then an online `promote()` where the start succeeds, then
  an offline primary start. All must be refused, with bytes unchanged and zero lease calls. Also assert that the role
  file read `primary` when the first ID was acknowledged.
- **Mutation.** Exempt from AD-2 a standby start whose role is MISSING or MALFORMED. AD-T2f must then fail.
- **Recorded limit.** The hand-written `standby` role file is listed in section 6. It is not tested as refused.
