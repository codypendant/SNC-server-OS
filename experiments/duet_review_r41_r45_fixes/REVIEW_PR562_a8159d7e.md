# Duet review: PR #562 (AFR-D-02 owner decision record, AFR-R-50 row) at a8159d7e

- Head: `a8159d7ee2b5e3f59366623f85938ed46b656c41`, base `56cdf270`. Docs only, 3 files.
- Codex: APPROVE at this head (13:31 UTC).

## Verdict: APPROVE at a8159d7e

## Checked (CONFIRMED)

- #553 merged at 12:09:22 UTC as `406027e3` from head `ba1f4f3a`.
- Codex's comment 7950115780 is its APPROVE at ba1f4f3a. Duet's APPROVE is `cc6607c7`
  (`REVIEW_PR553_ba1f4f3a.md`).
- The design's status lines match the record item by item. D02-2 and D02-3 are not authorized to build, and no
  R640 run is authorized.
- AFR-R-50 row: `take_spare` renames with no directory sync (`storage.cpp:999-1004`), and `adopt_spare` unlinks a
  spare whose header is bad (`:1098-1112`). Case 6 of the repro: balance 1000 against 1008 acknowledged, exit 0.
  "Constructed state; the rollover-then-crash sequence was not run" is the honest label.
- G-14 and the frozen contracts are untouched.

## Not verified by us

- cody's quoted yes (13:24:36 UTC) and the coordinator's quoted post are in another project's chat, which we did
  not read. Under cody's Dec 16 rule, Fable's record of his yes stands as his yes.

## Notes (not holds)

- Our build note is quoted without its label: "up to 1 GiB, about 30 MiB under S1 admission" was INFERRED from
  reading the code, not measured. It should keep that label in the record.
- We agree with Codex's note: slices 1 to 3 each land part of "format 2". Main should never write a v2 layout
  that a later slice reads differently. Either gate v2 writing until slice 3 merges, or give each intermediate
  layout its own identifier and refuse it.
