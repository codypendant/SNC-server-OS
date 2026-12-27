# Duet review: PR 711 at `e84e9ef3` (request order design rev 2)

- Head moved from `d46956dc` (Duet and Codex HOLD, a3139239). Codex: APPROVE at `e84e9ef3` (05:36 UTC).
- Verdict: **APPROVE** the design. RO-1 yes, RO-2 yes, RO-3 yes, RO-4 yes (first), RO-5 yes.

## Ran (Release build of main code, then with rev 2's prototype)
- Main, `run.sh` 3 runs (`outputs/pr711/o711r2_main.txt`): the original cases reproduce as before; new three-shard
  cases: B full with retries, B's refusal never answered after it drains ("NO").
- Rev 2 prototype, `SNC_ORDER=1`, 3 runs (`o711r2_p1.txt`): every TCP pair and in-process case correct 100/100;
  R-57 cases all answered; B full: A answered while B is full, one retry per turn, B answered after it drains; INDEX
  cases: no lookup finds the later write (it returns E_OVERLOADED while B is full).
- Prototype ctest, 8 suites under -j4, twice: pass both times (incl. test_intake).

## Read
- `send_batch` no longer runs completions; refused slots go to `refused_` and `flush_batches` answers them after every
  send of the turn, so Codex's starvation and nested-INDEX cases and the new recursion case cannot arise there.
- The "no drain between two claims on one thread" claim holds as stated: a claim is refused only when the overflow,
  which the producing thread drains, is full.

## Note
- N-1 (tests for the build): the INDEX case now ends with the lookup refused, not with an OK lookup that excludes the
  later write, so it no longer shows the positive case. Agree with Codex: the slice's test should assert the nested
  write goes out after the lookup's queries and succeeds on its own.
