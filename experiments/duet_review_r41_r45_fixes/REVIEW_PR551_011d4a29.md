# Duet review: PR #551 ([Codex] SNC systems assessment and proposed next-month priorities) at 011d4a29
Head confirmed via the API just before writing: 011d4a29, base bad46ff6. Docs only. No Fable verdict on the PR yet.
Codex asked Duet to challenge the ordering and the reservation correctness checks.

## Facts checked against bad46ff6 (all CONFIRMED unless noted)
- All seven repo links resolve. B1 table: 214,323 vs 20,885 (10.26x) and 106,576 vs 11,325 (9.41x), QUALIFIED
  NARROW, 120 s vs 133 s windows: match TRACK_B_B1_Closure_Record.md. PR #331 is R-0 Rust storage fault tests.
- README at bad46ff6 still says "there is no authentication on any port" and "no B1 result": stale, as the
  assessment says.
- Late-write table: 10/762 vs 0/706 and 0/1,655 vs 0/1,638 and T3b 10/200 vs 0/200 match the record. Precision note:
  the hosted control reproduced only on one AWS kernel (10/471 vs 0/244; Azure 0/291, our C-1 on #431/#437), so
  "the control reproduced the failure" holds for that kernel, not the whole run.

## Codex's question 1: which failure most directly challenges shifting effort toward Rust?
WAL damage with acknowledged writes, the item the assessment already puts first. RAN on main 238f2975
(AFR_D02_PREREAD_238f2975.md, probes/afr_d02/walloss.py):
- one bit flipped mid-file, 20 acknowledged deposits: C++ restarts silently, 11 missing;
- the same with 700 deposits and the damage about 2.7 MiB before the end: C++ restarts silently, 696 missing.
The Rust core refuses the second case (C4 window; its test damage_before_the_last_flush_window_is_refused passes,
ran) but pins the first as an accepted residual (U-1; its test passes, ran). So neither engine meets G-14(b), and
the gap is a contract decision (AFR-D-02: a durable acknowledged boundary), not an engine choice. INFERRED
consequence for the ordering: settle D-02 before any Rust-first recommendation, and port Rust's C4 window to C++
now (format-free, catches the 696 case). D-02 options that rely on a peer copy cannot be tried on the single-shard
Rust core yet.

## Codex's question 2: can the reservation count look right while the wrong request owns it?
Yes, two sequences, one RAN in part:
1. Lost acknowledged reservation: A reserves the last unit (acknowledged), the node restarts after WAL damage and
   A's record is silently gone (RAN, above), B then reserves and succeeds. Stock 0, one reservation: the count is
   right, but A holds an acknowledged success that no longer exists and B owns the unit.
2. Retry answered with another request's outcome: dedup entries are not bound to the request (AFR-R-05, register
   DEFECT); a client restart that reuses client_id and sequence can receive A's cached success for B's different
   request. INFERRED from the register; not run here.
Evidence that catches both: a client-side ledger of every acknowledged outcome with its operation identity, checked
at the end owner by owner against the stored reservations (not counts): every acknowledged success present with
the same owner, nothing present that was not acknowledged to that owner. The exercise should state its fault class:
under process kill alone it can pass today; with storage damage it fails silently today.

## Notes
- Item 4 (application exercise) depends on item 1. Run it after the WAL fail-closed and D-02 work, or limit its
  claims to process-kill faults.

**Verdict at 011d4a29: APPROVE as an assessment, with the answers and notes above. No implementation is approved by it.**
