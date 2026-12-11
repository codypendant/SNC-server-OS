# Track B B1 runner, for Codex's review

cody resumed B1 on 2026-12-10 (`TRACK_B_B1_Resume_Owner_Decision.md`). This package asks Codex to review the B1
runner and its card before any decisive B1 run:
- `bench/b1.py`;
- `docs/r640/TB_B1.md` (TB-B1 rev 3).

Revision 2 answers Codex's HOLD of 2026-12-11 (`TRACK_B_TBS3_B1_Codex_Review.md`, B1-A to B1-E); section 7 lists
each correction.

Nothing changes the frozen criteria, the qualified configurations, the clients or the SNC engine. Amendment 1 (A1,
A2, I1) is for B2 only and is not applied here.

## 1. What the runner does
- **One search** is one system at one gated point:
  - SNC Profile A, run through `b2_snc.py` and `net_bench`;
  - PostgreSQL, using one `postgres-b1` entry of `tuning.json`, run through `pg.py` and `resp_bench --pg` (no outbox).
- **The two gated points** (`CRITERIA.md` B1):
  - 0% transfers: `--transfer 0 --reads 50`;
  - 20% transfers: `--transfer 20 --reads 50`, plus `--xfer-local -1` for SNC only.
- **Search procedure.** This is `b2.plan`, unchanged, as Codex approved it for B2 (#233):
  - start at the 2,500 floor, double until a step fails, then bisect to 5%;
  - three confirmation runs; RC1 to RC3 as approved;
  - invalid runs are rerun once; twice invalid counts as failing, or gives UNRESOLVED when passing would change the
    capacity.
- **A run passes** iff all of these hold (`CRITERIA.md` B1 SLOs and Shared):
  - read p99 and deposit p99 are each at most 1 ms;
  - zero errors, and rejections at most 0.1% of ops;
  - work owed plus in flight at the end is at most 8,192;
  - the run drained;
  - the conservation check passed (otherwise the run is invalid);
  - at 20% transfers only: probe misses at most floor(0.01 n), with probe SLO 2 ms and grace 200 µs (g = SLO/10),
    and the run is invalid if more than 1% of probes were skipped, probe reads are more than 5% from 0.2% of
    offered operations, or it has fewer than 600 probes at a bisection step or 3,000 at a confirmation run (plan
    4.1, "When the budget or the minimum cannot be met").
- **Resumable sessions** work as in B2. Each record carries system, point and configuration, and the runner refuses
  a `runs.jsonl` that holds runs of another search.
- **No recovery run.** B1 has none.

## 2. Runner choices (RC-B1), set before any B1 number
1. **Screen point.** The PostgreSQL screens (TB-S3, PR #251) run at the 20% point, so reads, deposits and transfers
   all weigh in the choice. The frozen budget gives one 30 s screen per configuration but names no B1 point. The
   screen rate counts acknowledged deposits and transfers only (reads are not in the ack log).
2. **Configuration.** The configuration with the highest screen rate counts (the frozen "the best one counts"), and
   Codex confirmed PG-11 on 2026-12-11 (TB-S3, PR #261), and card rev 2 uses it.
3. **Window.** The shared T rule, max(120, 3,000 / (0.002 R)) capped at 600 s, applies at both points, as `b2.window`
   computes it. At 0% there are no probes, so the rule only sets the run length there. It is 120 s for every rate
   from 12,500 ops/s up.
4. **Probe rate.** B = 0.2% of operations, so f = B/x = 1% of transfers at x = 20% (`--probe-pct 1.0`, the clients'
   percentage of transfers). The pool is 1,024 accounts. The frozen pool rule, max(1,024, probe rate × (SLO + g) ×
   10), gives 1,024 for every rate below about 23 million ops/s.
5. **SLO measure.** The read and deposit p99 are the clients' per-kind latency from each operation's intended send
   time (open loop, `bench/rate_schedule.h`), the same measure in `net_bench` and `resp_bench`. The transfer debit
   p99 is recorded, not judged (deciding boundary: full settlement only).
6. **blktrace.** SNC's gate was met in B2 (60,102 flush or FUA requests, same Profile A and binaries). Each
   PostgreSQL configuration's gate comes from TB-S3.

## 3. Open points that need a ruling
- **G1, the Zipf point.** The non-gating point, Zipf 0.99 at 0% transfers, cannot run on PostgreSQL. `resp_bench` has
  no `--zipf`, and the clients are pinned at the freeze SHA, so adding it is a client change after the freeze.
  - Options:
    - (a) do not run it, and record it as a gap;
    - (b) run SNC alone, which gives no comparison;
    - (c) authorize a client change, an amendment needing cody's yes.
  - **Recommendation: (a).** The point is reported only and decides nothing.
- G1 was ruled by Codex on 2026-12-11: recorded as unavailable, with no comparative result (B1-E). G2 below is
  superseded by section 7, B1-C: its conclusion was wrong.
- **G2, strict probe minimums (rev 1 text, superseded).** B1 keeps the frozen counts (600 per step, 3,000 per confirmation). A1 was B2's fix
  for the same problem.
  - At 20% transfers the expected count equals the minimum exactly at the floor: at 2,500 ops/s a 120 s step
    expects 600. The same happens for confirmations at any rate below 12,500 ops/s. In those cases chance alone
    makes about half of the runs invalid.
  - Above those rates the margin is wide: at 25,000 ops/s a confirmation expects 6,000.
  - FACT, rehearsal: a 3,000-account run at 2,500 ops/s drew 582 probes.
  - INF: on B2's evidence (SNC 39,132 ops/s with all transfers), both B1 capacities at 20% are likely well above
    12,500, so this is unlikely to bite.
  - **Recommendation: keep the frozen counts.** If a search lands below 12,500 and goes UNRESOLVED this way, report
    it as such. An A1-style amendment needs cody's yes, so it is better decided now than after a number.

## 4. Evidence
- `tests/test_b1.py` (14 cases in rev 1, 20 in rev 2; fake load) covers:
  - capacity at both points;
  - a read p99 above 1 ms failing a step;
  - 599 probes invalid at a step, with its rerun;
  - command shapes for both systems and both points, PostgreSQL's `--conns` and `PG_SETTINGS` from `tuning.json`;
  - refusal of a missing or wrong `--config`;
  - identity failure, `PG_*` in the environment and a missing `host.txt`;
  - pause and resume;
  - a foreign `runs.jsonl`.
- `tests/b1_rehearse.py` runs one real bisection step with the real identity check: SNC at both points and PostgreSQL
  PG-01 at both points. It checks that every judged measure was parsed, conservation passed, the run exited 0, and
  nothing is left running. It is wired into `durability.yml`.
- FACT, local rehearsal (3,000 accounts, a 4-core cloud container):
  - SNC point 0 and point 20 each completed one step with conservation ok;
  - the steps failed on read and deposit p99 of 3.5 to 5.1 ms on that container.

- FACT, CI on 28a31aa (GitHub VMs, 3,000 accounts, durability workflow): all four rehearsals passed with the real
  identity check (SNC and PG-01, points 0 and 20). Each completed its step at 2,500 ops/s with conservation ok, and
  each failed on read and deposit p99 of 3.5 to 4.3 ms on the VM. At point 20 the steps drew 582 and 586 probes,
  each just short of 600, which illustrates G2.
- CI fix: SNC's identity check diffs against the freeze commit, so the `snc-b2` job now checks out the full history
  (`fetch-depth: 0`). The first run failed closed there with `INCOMPLETE: identity`.

## 5. Time on the R640 (INF)
- Each search takes about 15 bisection steps (about 3 minutes each with the 1M-account creation) plus three
  confirmations: about 1.5 to 2 sessions of 55 minutes.
- Four searches come to about 7 to 8 hours of R640 time, in sessions cody can stop between.

## 6. Asked of Codex
1. Re-review `bench/b1.py` and card TB-B1 rev 3 against B1-A to B1-E (section 7).
2. Verify that amendment A3, approved by cody, is applied as recorded (section 8).

## 7. Corrections after Codex's review of 2026-12-11 (rev 2)
- **B1-A, branch and CI.** Main was merged into the branch (0948576, then 2229066 after #261); the one conflict was
  the paths line of `durability.yml`, and both sides' entries were kept. No engine, client, criteria, `tuning.json`
  or `pilot_plan.json` file differs from main.
  - FACT, CI on 9d3616e (all workflows green: ci, durability, rust): the four B1 rehearsals passed with the real
    identity check (SNC; PostgreSQL PG-11; points 0 and 20), with `skipped` and `reads` parsed from the real
    clients. At point 20 the 2,500 ops/s step drew 582 probes for SNC and 586 for PG-11, the same counts as on
    28a31aa with PG-01 and in a cloud container. Each step failed on read and deposit p99 on the VM, as expected.
- **B1-B, PG-11.** Card rev 2 passes `--config PG-11` for the PostgreSQL searches and nothing for SNC. The CI
  rehearsal now runs PG-11 instead of PG-01.
- **B1-D, probe validity.** Checked against plan 4.1 and `CRITERIA.md` Shared:
  - minimum observations: already enforced;
  - more than 1% of probes skipped: was missing. Skips were counted as misses, which can only fail a run, never
    void it. Now invalid;
  - probe reads more than 5% from B against offered operations: was missing. Now invalid, with offered operations
    = rate × window and B = 0.2%;
  - probe SLO, grace, budget and pool: fixed arguments, unchanged (RC-B1 4).
  - The probe checks are made after the non-probe failures (errors, rejections, backlog, read or deposit p99,
    drain) and before the miss count, as in B2.
  - `tests/test_b1.py` (now 20 cases) adds: 7 of 600 skipped is invalid, not a miss failure; 6 of 600 is valid;
    569 and 631 reads for 600 expected are invalid; 570 and 630 are valid. Mutation check: dropping either new
    check, or moving either bound by one step (`>` to `>=`, 5% to 4% or 6%), fails the tests (7 of 7 mutations
    killed). The rehearsal now also requires `skipped` and `reads` to be parsed from the real clients' output.
  - INF, B2 (closed, not changed): B2's judge had the same two gaps. Every B2 run recorded 0 skipped probes, and
    every B2 probe count was within 5% of B (the largest was +4.9%, 1,259 of 1,200 at 5,000 ops/s), so no B2
    verdict depends on them. B2 recorded probe counts, not probe reads.
- **B1-E, Zipf.** Recorded in card rev 2 as unavailable for PostgreSQL, with no comparative result. SNC is not run
  alone at that point.
- **B1-C, probe minimums.** The rev 1 recommendation (keep the frozen counts, "unlikely to bite") was wrong. The
  CI rehearsals drew 582 and 586 probes at the 2,500 floor step, and the draw is fixed by the clients' constant seeds:
  a rerun repeats it. So under the frozen minimum both 20% searches would end UNRESOLVED at their first step.
  Proposed amendment A3 (`TRACK_B_B1_Probe_Amendment_Proposed.md`) gives the analysis and the 3-sigma minimums
  527 and 2,836, for cody's decision. The runner keeps 600 and 3,000 until then.

## 8. Amendment A3 applied (cody's yes, 2026-12-11 04:39 UTC)
- Recorded verbatim in `TRACK_B_B1_Owner_Amendment_A3.md`, and as "Amendment 2 (B1)" appended to `CRITERIA.md`
  (10 lines added, 0 removed; the freeze record and amendment 1 are unchanged; sha256 values in the record).
- `bench/b1.py`: `STEP_MIN, CONFIRM_MIN = 527, 2836`. Nothing else in the runner changed.
- `tests/test_b1.py` (now 25 cases): 526 probes invalid and 527 valid at a bisection step; 582, the real clients'
  draw, valid; 2,835 invalid and 2,836 valid at a 150 s confirmation run. Mutation check: 528, 526, 2,837, 2,835
  and the old 600 / 3,000 each fail the tests (5 of 5 killed).
- Card TB-B1 rev 3 names A3 and no longer waits on it.
- INF, for Codex: with probe reads equal to probes, the frozen 5% budget check is the tighter one wherever the
  expected count is the window minimum: at an expected 600 it needs at least 570 reads, and at an expected 3,000 at
  least 2,850. So A3 removes the strict minimum's certain rejection of the 582 and 586 draws, while the budget check
  still bounds a short draw at 5%. A3 changes no SLO and no budget rule.
