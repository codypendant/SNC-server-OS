# Duet re-review: PR #553 (AFR-D-02 design) at ba1f4f3a

- Head reviewed: `ba1f4f3a1ab055707b0284464ab8cb5b0f3c6a3a` (53f36da9 plus one docs commit). Head rechecked just before writing: unchanged, PR open.
- Baseline main: `238f2975`.
- Prior Duet verdict: HOLD at 903c1772 (`REVIEW_PR553_903c1772.md`, f6494651).
- Codex verdict on the same head: APPROVE (PR comment 2026-12-22 12:04 UTC), lifting its four holds.

## Verdict: APPROVE at ba1f4f3a, as a proposed design and experiment record

This approves the design document and the repro only. No implementation exists yet; the implementation PR needs its own review.

## Our holds from 903c1772

| Hold | Status | Basis |
|---|---|---|
| F-1: the in-log seal misses U-b | RESOLVED (CONFIRMED by reading) | The in-log seal is removed; the end-of-log rule no longer depends on a seal record. |
| F-2: a seal frame fails `last >= first` | MOOT (CONFIRMED by reading) | No seal frame exists in the revised design. |
| N-1: D02-3 selection order | RESOLVED (CONFIRMED by reading) | Coverage first, cost second; UNRESOLVED when no candidate qualifies. |
| N-2: bytes and degraded switching | RESOLVED as documented limits (CONFIRMED by reading) | Bytes noted; degraded switching is labeled UNRESOLVED, which is honest. |
| N-3: repro checks | RESOLVED (CONFIRMED by run) | The repro checks exit status and the diagnostic. |

## Repro rerun at ba1f4f3a (CONFIRMED)

- Built `experiments/afr_d02_silent_loss/repro.cpp` against the 238f2975 build. Two runs, both exit 0.
- Run 1 output matches the recorded `output_cxx.txt` line for line (temp dir names excluded). Run 2 matches run 1.
- Case 4 refuses with "WAL gap before segment (spec C4)", as the document says.
- Our own probe on 238f2975 (`probes/afr_d02/walloss.py`) agrees: mid-file flip 11/20, zero block 11/20, last-record flip 1/20, and 696 of 700 acknowledged deposits lost with a flip about 2.7 MiB back, all with no message.

## New attacks on the revised design

1. **Spares are created fresh (CONFIRMED by reading storage.cpp:1072-1095).** `SegmentPreparer::prepare` uses O_EXCL plus fallocate, so a spare never holds stale records. HeaderFirst's B.4 refuse case (records behind a missing header) is therefore not reachable by a crash alone; it needs outside damage or a reused file. No hold: the refuse is still the right answer for that input. The build should say which inputs reach it, so a test does not claim to cover a crash path.
2. **U-a exposure scales with flush size (INFERRED from code reading, not run).** C++ has no per-flush cap (up to 1 GiB; about 30 MiB under S1 admission). The newest acknowledged flush is the window U-a leaves exposed, so under load that window can hold about 30 MiB of acknowledged writes, not a few KiB. The document should state the residual in bytes of acknowledged data, not only as "the last flush".
3. **Spaced mirror spacing (INFERRED).** "More than the largest write apart" combined with no per-flush cap could mean more than 1 GiB of spacing. If the mirror is chosen, the build needs a stated cap or a different spacing rule.
4. **Codex's build notes (agree).** Classify every stream read-only before any B.4 cleanup runs, and qualify B8 and D02-1 as needing a surviving later frame.

## Limits

- No implementation exists; nothing here tests detection or refusal code.
- Items 2 and 3 are from reading, not from a run.
- The TLS job failure at this head (`test_health` T10) is outside this PR; not investigated here.
