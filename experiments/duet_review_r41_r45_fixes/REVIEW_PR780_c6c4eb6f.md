# Duet review: PR 780 at c6c4eb6f (Rust witness follow-up)
Head checked with gh api at start and end: c6c4eb6f40be24ead30f458b2c2042895458e526. No earlier Duet review.
Codex: no verdict found. A fresh reviewer's HOLD at f613e406 (TMPDIR through sudo) is answered by own_net.sh.

## Verdict: FINDINGS (one, low severity)

## F1: the 20-digit limit also applies to request lines, a new difference from C++
`Line::number()` (rust/src/witness.rs) is shared by the state-file reader and request parsing. C++ request parsing
(strtoull, snc_witness.cpp ~477) takes a zero-padded 21+ digit number. Probe (probes/780_digits_probe.py), same lines to both witnesses:
- `PLACEMENT CAS 000000000000000000001 c`: C++ OK, Rust NO bad request (and every later CAS then differs).
- `READY <uuid> 1 after=000000000000000000001`: C++ goes on ("NO group 0 is not watched here"), Rust NO bad request.
- `DEBUG SET-COUNTER 000000000000000000001`: C++ OK, Rust NO bad request.
Head: 5 differences in 14 lines. Base 0d9a7d3b (main before this PR): 0 differences (probes/780_digits_probe_base.out).
The README now lists "at most 20 digits" among differences "none in a message between correct processes", and no correct proposer
pads numbers, so this is disclosed and not a safety issue. But the PR body calls it "as in C++'s state file"; for requests it moves away
from C++. Suggest: limit only in the state-file reader, or Cody/Fable accept the README line as a decision.

## Ran (counts)
- `cargo test --release`: 89 passed, 0 failed; `cargo fmt --check` OK.
- `tests/witness.rs --ignored` vs C++ snc_witness, seeds 1, 2, 3, TMPDIR on /dev/shm: 9/9 each (27/27). Run as root without own_net.sh
  (no `ip` command here).
- Mutants (probes/780_mutants.sh, c6c4eb6f_mutants.log): limit removed -> `the_same_starts_are_refused` fails; limit 21 -> fails;
  verb cut 40 -> 41 -> survives (PR says the trace cuts have no test).

## Not run
own_net.sh (no `ip` here; the TMPDIR change was read, not run as a non-root user); clippy; Python process suites with Rust witnesses
(test_witness_hardening, test_paxos_ballots, test_health, test_ready_order, ...); a comparison of `verb` with C++ verb_of on inputs.
