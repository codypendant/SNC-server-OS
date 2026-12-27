# Duet review: PR 703 at `afb88e34` (register: AFR-R-13 guarded under --witness since #692)

- Head rechecked. Codex: no comment or review on #703 at the time of writing.
- Verdict: **APPROVE** at `afb88e34`, two notes (not blocking). Docs only; no code differs from 8789a4a2 (= main).

## Ran
- `tests/test_promote_guard.py g1 g8` at this head's code: pass (g1: SIGUSR1 alone, bare PROMOTE, own term,
  term + 2 and unnamed FORCE refused; g8: a redelivered PROMOTE gives one promotion).

## Read
- `tools/snc_server.cpp` admin handler: with `witnesses.empty()`, bare `PROMOTE` raises SIGUSR1 with no term check and
  `PROMOTE <term>` is "NO unknown request". Under witnesses: `<term>` must be term + 1, uuid must match, proof unless
  FORCE; the main loop then re-checks term + 1, proof, and a SLOT read naming this slot at that term. Both FORCE and
  the witness form need the record, as the row says. Existing no-witness tests use bare PROMOTE (`test_fail_closed`).

## Notes
- N-1: the row cites g8 for "bare PROMOTE is refused"; g8 is the redelivery case. g1 alone covers bare refusal.
- N-2: without witnesses, a plain SIGUSR1 to the standby process also promotes, not just admin `PROMOTE`
  (code read). The "still open" sentence could say so.
