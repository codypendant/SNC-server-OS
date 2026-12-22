# Duet review: PR #566 (refound RF-1 condition met, T13 second half) at 00cbef58

- Head: `00cbef58`, base main `b264ece0` (#561 merged). Changes `AFR_AUTHORITY_REFOUND.md`, the guarantees row
  86 and AFR-R-19, and `test_refound_state.py` (`holder`).
- Codex: HOLD at 73f23773 (T13 second half missing). Fable added `holder` at 00cbef58. No Codex verdict on
  00cbef58 yet when this was written.

## Verdict: APPROVE at 00cbef58

## Is "every section 10 test passes" true? (CONFIRMED by reading; runs as stated)

| Design test | Where |
|---|---|
| T1 A1, A3, A5 | `test_refound_state` a1, a3 (#561), a5 |
| T2 | unreplaced |
| T3 | n2, n2lost (#561) |
| T4 N4a, N4b, N5 | n4a, n4b, n5 (#561) |
| T5, T11, T12, T16 | `test_lease_authority.cpp` `rebind()` (labeled T5, T11, T12, T16 at lines 2549-2650) |
| T6, T7 | lostcommit |
| T8, T9 | refuse |
| T10, T15 | accepted |
| T13 first half | inmemory |
| T13 second half | holder (this PR) |
| T14 | emptybackup (#561) |

- Runs here: the full `test_refound_state` (21 scenarios) passed 2 of 2. The binaries were built from #565's head,
  which is main `15a84236` plus the storage fix; the fix does not touch these paths.
- CI: the #561 tests passed in CI at 9d9c7b29 ("build + fast tests: success"). `holder` has not run in CI yet,
  because every job at 00cbef58 stops at the OpenSSL gate (#564).
- Not rerun by us: T5's two mutant sub-claims (floor check, lease + 1). They rest on earlier reviews of #495.

## Mutants on holder (CONFIRMED)

- Holder refusal removed: holder fails ("refound went on without the holder's block").
- Witness `next` values dropped from F: holder's covered case fails ("an acked ID minted again").

## Notes for cody (not holds; this records his RF-1 decision, which he asked us to review too)

- N-1 (CONFIRMED by reading): RF-1's support rests on operator steps that no shipped tool performs. The tool
  takes `--floor` as given. Taking F as the max over directories, in-memory holders and every state file, refusing
  when an expected holder reports nothing, and judging that newer copies "cover" a holder are all done by the
  test's own Python helper. The rows say "carried out by the refound procedure (4.4)", so the scope is stated.
  INFERRED consequence: a mistake in those steps reissues IDs silently, as `n2lost` shows. A tool that computes F
  and makes these refusals would move the procedure from operator discipline to code.
- N-2: row 86's lead cell still reads "**out of contract** (proposed)" before the new "is supported" clause. A
  reader skimming the table sees "out of contract". "Out of contract, except a declared refound (RF-1): supported"
  would read correctly.
- N-3: the status of `holder` in CI should be confirmed once #564 lets CI run, before this counts as CI-backed.

## Re-review at 6b8760b7 (2026-12-22 17:25 UTC)

- New commits since 00cbef58: `d8d1faa2` (docs, one cell) and `6b8760b7` (main `cab7ffd7`, #564, merged in).
- `git diff cab7ffd7 6b8760b7` touches only the PR's three files. The refound doc and the test file are
  identical to 00cbef58. The merge carried no other change (CONFIRMED).
- **N-2 acted on:** row 86's lead cell now reads "**out of contract** (proposed), except a declared refound of
  the `leases` machine, which is **supported** for ObjectID uniqueness (RF-1, below)". That fixes the skim
  problem. Main's AFR-R-50 row survives the merge.
- **N-3 acted on by the merge:** CI at 6b8760b7 ran `test_refound_state`, including `holder`. It passed
  (13.11 s), and fast tests show 86 of 86 passed (job 157849749871). TLS tests were still running when checked.
- **N-1 not acted on, by choice:** Fable recorded it for cody. No tool computes F or makes the holder refusal;
  the guarantee still rests on the operator following 4.4 exactly. That is cody's call.
- Codex: no verdict at d8d1faa2 or 6b8760b7 when checked. Its last verdict is the HOLD at 73f23773.
- **Verdict at 6b8760b7: APPROVE.**
