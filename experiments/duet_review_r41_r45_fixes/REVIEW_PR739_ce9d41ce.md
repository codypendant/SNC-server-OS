# Duet review: PR #739 (AFR-R-60 T1) at ce9d41ce6bbcfd217d2159954128281ffdea6939

- Base: main 3fb53192 (merge-base 497cb7d3). Commits: b3eb44d7, ce9d41ce (test-only fix to g20).
- Codex: "Codex independent review at `ce9d41ce...` — APPROVE T1" (static, no local rerun); one nonblocking note
  (PROMOTE parser saturating strtoull at kMaxTerm). That note is addressed in PR #748 at b99f8f91 (parser now refuses
  t > kMaxTerm), not in this PR.
- **Verdict: APPROVE ce9d41ce.**

## Ran (RelWithDebInfo build of ce9d41ce, /tmp/duet739/b739, OpenSSL /home/user/openssl-3.5.10)
| What | Runs | Result |
|---|---|---|
| test_lifecycle, test_lease_wire, test_lease_authority, test_replication, test_cluster, test_migrate, test_xnode | 1 each | all pass |
| tests/test_promote_guard.py (g1..g20, plaintext) | 1 | pass (g20: failover into 2^64-2, nothing decided after) |
| Mutant M1: promote ignores `term` (no check, `++sb_.term`, stop_standby(sb_.term+1)) | 1 | caught: test_lifecycle.cpp:853 (T1 "refused" lambda) |
| Mutant M2: witness bound `base.term >= kMaxTerm` removed | 1 | caught: test_promote_guard g20 asserts; record went to (9, 2^64-1, 0, True) |
| Mutant M3: engine `term > kMaxTerm` bound removed (exact-successor check kept) | 1 | caught: test_lifecycle.cpp:853 (promote(2^64-1) from 2^64-2) |
Sources restored after each mutant (git checkout); tree clean.

Not run: TLS job, slow suite, older-witness mixed upgrade, test_pilot (shallow-clone issue per PR body), a PROMOTE
parser test at kMaxTerm (Codex's saturation note) - inferred only.

## Read
- engine.cpp promote(term): check `term > kMaxTerm || term != sb_.term + 1` is under control_mu_ and after the role
  check, before refuse_counter_history, barrier, stop_standby and lease-block work: no side effect before it
  (only the test-only g_debug_promote_at_control flag). sb_.term = term replaces ++.
- recover(): superblock term > kMaxTerm refused. seed.cpp: seed header > kMaxTerm refused. replication.cpp admit:
  Hello > kMaxTerm refused (as kRefusedSpace, after the older-term check).
- snc_witness.cpp: bound compares before adding (`base.term >= kMaxTerm`), so no wrap even for legacy state at MAX.
  Other term arithmetic in the witness (`term + 1 == st.term` at 1145, `st.term + 1` in trace/decided_term) only runs
  after a successful proposal, so it is bounded by the same check (inferred).
- snc_server.cpp: no-witness PROMOTE stores term+1; raw SIGUSR1 without witnesses uses eng.term()+1; with witnesses
  t==0 is refused by the guard. 20-digit parse with strtoull: saturates at 2^64-1, so at term kMaxTerm a 20-digit
  overflow string would pass the admin check (`t == term+1`) and be refused only by the engine (Codex's note; inferred,
  not run; reachable only at kMaxTerm, which the witness bound already prevents).

## Attack / deviations
- Design 6.1(6) also asked promote to recheck the proof under the lock. T1 drops this (PR body says so). Argument: under
  T2 only an adoption invalidates a proof and it always raises sb_.term, which the locked exact-successor check catches.
  I agree for the current code (inferred from reading T2: proof validity is `proven_ == now + 1`, and `now` only
  rises with sb_.term). If a later change can clear a proof without changing the term, this check must come back.
- Older witnesses: an un-upgraded witness can still decide 2^64-1; the engine refuses it (M3 shows the engine bound is
  load-bearing). Upgrade order "witnesses first" is stated in the PR. Not run.
