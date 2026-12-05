# Track B B2: runner and card for Codex review (readiness before any decisive run)

Status: FOR RE-REVIEW after Codex's HOLD of 2026-12-05 (disposition below). Nothing here has run on the R640. The decisive B2 runs start only after Codex's review and cody
handing over `docs/r640/TB_B2.md`.

Authority: cody's P-B approval (build the Track B harness and the R640 runs) and Codex's screen-selection review
(`TRACK_B_Screen_Selection_Codex_Review.md`): RS-02 and OB-02 selected; B2 measures full durable settlement; low-rate
and UNRESOLVED rules reported honestly; no substitution after results; no SNC engine change, tuning, threshold change
or pivot. Labels: FACT (checked), INF (inferred), RC (a runner choice where the frozen text leaves room; Codex rules).

## What is in the package
| File | What it does |
|---|---|
| `bench/b2.py` | One system per call (`snc` Profile A, `restate` RS-02, `outbox` OB-02). Bisection, three confirmations, one recovery run; judges each run; resumable from `runs.jsonl`; stops before a run that would not fit the session |
| `bench/b2_snc.py` | Starts `snc_server` in Profile A exactly as `bench/pilot.py` does (8 shards), runs `net_bench`; `--identity 833ef22` fails closed on any engine, CMakeLists, `net_bench` or `resp_bench` change since the freeze or a dirty checkout |
| `bench/b2_recover.py` | The recovery run: load, `SIGKILL` of every process of the system, restart on the same data, time to serve, time to settle, then the ack-log judge as at a mark taken at the kill |
| `bench/root_prep.sh` | Now starts the blktrace sampler only when configuration IDs are given (B2: `SNC` only) |
| `tests/test_b2.py` | 29 checks with a fake load: bisection, confirmations, step-down (and its clamp at 2,500), invalid once/twice, UNRESOLVED, workload vs harness exits, undrained = fail, the frozen probe minimums, identity failing closed, floor, recovery, pause and resume to the same result, a torn `runs.jsonl` line, SIGTERM (servers in their own session included), the flush/FUA gate on resume, fail-closed starts |
| `.github/workflows/durability.yml` job `snc-b2` | Runs the test, then dm-log-writes (20 marks, `write_cache` write back, `fua` 0) against `b2_snc.py`, so the wrapper that runs SNC on the R640 is the one qualified. The device is 2 GiB: Profile A preallocates about 1.1 GiB of WAL for 8 shards, and the first CI run on 1 GiB failed with ENOSPC (FACT, reproduced on a loop device) |
| `tests/b2_rehearse.py` | Recovery rehearsal per system at small scale, run in CI (below) |
| `docs/r640/TB_B2.md` | The card: one session of one system, about 55 min, rerun until `DONE` |

Unchanged (FACT, `git diff 833ef22 HEAD -- src CMakeLists.txt bench/net_bench.cpp bench/resp_bench.cpp` empty):
the engine and both clients. Unchanged by this package: `restate.py`, `pg.py`, `snc.py`, `identity.py`,
`tuning.json`, `pilot_plan.json`, `CRITERIA.md`.

## Shorter cards (heat): the split, and why it does not change what is measured
- Each run (bisection step, confirmation, recovery) creates its own 1M accounts on fresh data, so no run depends on
  the one before except through the next rate to try. The runner derives that rate from `runs.jsonl` alone, so a
  session can end after any run and the next session continues with the same sequence (test `resume`: sessions of
  3 runs reach the same runs and result as one long session). INF: the measured quantities are unchanged.
- Per system, per session: about 5 to 10 min setup, a 45 min runner budget, the push. A run cut short (heat, 6a) is
  not recorded and runs again whole.
- Host state is set and recorded at every session (governor, `numa_balancing`, idle baseline), since a power-down
  resets it. Results go to `r640-dc1-b2-SYSTEM` at the end of every session.
- What the split does change, for Codex to accept or refuse: confirmations of one rate can land in different sessions
  (between them the host is powered down and set up again). INF: the frozen text asks for three runs, not three runs
  in a row; each is recorded with its session.

## Readiness gates
Verified (FACT unless marked); Codex's final review of 4b36893 accepted the six HOLD fixes:
| Gate | Evidence |
|---|---|
| Selections fixed before B2 | RS-02, OB-02 approved (#232); the runner reads them from `tuning.json` by ID; no other ID can be run |
| Durability, baselines | RS-02 and OB-02 qualified with dm-log-writes on the GitHub VMs (`qualify.yml`, TB-S1/S2 records) |
| Flush/FUA, baselines | RS-02 and OB-02 10 s blktrace samples at their first R640 runs (screens): `TBS1_RESULT.md`, `TBS2_RESULT.md` |
| Identity, baselines | `identity.py --config RS-02/OB-02` runs before each session; a mismatch stops it before any run (test) |
| SNC engine unchanged | `b2_snc.py --identity 833ef22`, before each session, plus `snc_server` and `net_bench` hashes |
| SNC Profile A | `pilot.server_args(plan, "A", ...)` from `pilot_plan.json`, as the pilot runs it; recorded in the identity file |
| Full settlement decides | the probe miss rule, conservation check and backlog decide each run; debit p99 is recorded only |
| Root stays with cody | the card's only `sudo` is step 2 in cody's own terminal; no password anywhere |
| SNC durability in the B2 wrapper | CI job `snc-b2`: dm-log-writes 20 marks against `b2_snc.py` (Profile A, 8 shards), green on the final head |
| Recovery path, all three systems | rehearsals in CI, green on the final head (table below) |
| Runner and card reviewed | Codex final review 2026-12-05: approved for merge; RC1, RC2, RC3 accepted |

Open, before the decisive runs:
| Gate | State |
|---|---|
| O1 SNC flush/FUA (per configuration) | Not taken yet. CRITERIA takes it "at that configuration's first R640 run": the sampler starts 20 s into SNC's first B2 run and the runner stops the session (`INCOMPLETE`, nothing judged) if the sample has no flush or FUA request |
| O3 Owner decisions D1 (probe tolerance) and D3 (kill window) | CLOSED 2026-12-05: cody approved both as amendment 1 (A1, A2) and confirmed D2 (I1), `TRACK_B_B2_Owner_Amendments.md`. The runner applies them (527/2,836 probes; kill aimed at 130 s, 120 to 140 s) |
| O7 Owner authorization of the R640 B2 runs | not given; the card is not handed over until it is |
| O4 Zipf 0.99 point and the Restate SDK-on-spare-cores sensitivity run | reported-only items in plan 4.3; NOT in this runner. Proposal: a separate short card after the gated runs, so they cannot affect the gated sequence |
| O5 R640 SSD power-loss protection | UNVERIFIED (carried limitation), unchanged |
| O6 TB-1 | recorded INCOMPLETE (Codex 2026-12-04). It showed Restate missing every probe at 2,500 ops/s in its configuration then; B2 decides that for RS-02 under these rules |

## Codex HOLD of 2026-12-05 (`TRACK_B_B2_Codex_Review.md`): disposition
As of the HOLD fixes. Owner amendment 1 (2026-12-05, `TRACK_B_B2_Owner_Amendments.md`) has since replaced the
probe minimums (now 527/2,836) and the kill window (now aimed at 130 s, 120 to 140 s); rows 3 and 6 are history.
| # | Finding | Disposition |
|---|---|---|
| 1 | Identity must check git exit codes, fail closed | FIXED. Every git call checks its exit code; any git, file or parse error prints `"identity": "failed"` and exits 1. The freeze is resolved as a commit (`833ef22^{commit}`), so an unknown SHA fails instead of diffing nothing. Tests: unknown freeze commit, git error (`GIT_DIR` broken). Before the fix both returned 0 on a clean checkout (FACT) |
| 2 | A nonzero exit must never pass; workload vs harness | FIXED. A run whose own measures fail is a workload failure (fail), whatever the exit. A nonzero exit whose measures do not fail (pass, or unparsable) is a harness failure (invalid, rerun once). Tests: exit 3 with passing measures is invalid and reruns; exit 1 with failing measures is fail |
| 3 | Probe minimums; 3 sigma changed the semantics | (then) REVERTED to the frozen counts: a bisection step needs at least 600 probes, a confirmation run at least 3,000 (tests: 600 passes, 599 is invalid). The conflict is decision D1 below |
| 4 | Preserve UNRESOLVED | FIXED. A bisection step invalid twice ends the search as UNRESOLVED (had it passed, the capacity would differ; at 2,500 it is UNRESOLVED, not "below 2,500"). At a confirmation rate, an invalid-twice run is UNRESOLVED only when the other runs there pass; a real fail among them decides (step down) since passing would change nothing. Tests for all three |
| 5 | Recovery below 2,500 is not 80% of capacity | FIXED. No recovery run without a measured capacity (below 2,500 or UNRESOLVED); the DONE line says "recovery not run ... not comparable". The ruling on what that means for the settle-time leg is D2 |
| 6 | Crash-recovery rehearsals; 130 s vs 120 s | DONE, see "Recovery rehearsals". The kill then aimed at 122.5 s and had to land 120 to 125 s after the first operation (now 130 s, 120 to 140 s under A2); the settle bound is now also enforced after the loops. Timing tolerance is D3 |

## Recovery rehearsals (disposable hosts, never the R640)
`tests/b2_rehearse.py SYSTEM`, in CI for all three systems (`durability.yml`: `snc-b2`, `restate`, `postgres` jobs,
on GitHub VMs), with the system's selected configuration (`b2.env_for`: RS-02, OB-02, Profile A), 3,000 accounts, at
small rates (SNC 1,000, Restate 200, outbox 500 ops/s). Each runs `bench/b2_recover.py` twice:
- as B2 runs it: passes only if exit 0, `settled`, the kill landed inside the accepted window (`b2.LOADED`, now 120 to 140 s) after the first operation (ack log),
  every process of the system was killed (snc_server; restate-server and snc-restate; postgres and the psql outbox
  workers), every account acknowledged before the kill is present with money conserved (judge `bad` 0, `must` > 0),
  settle time ≥ serve time, and nothing the rehearsal started is left running;
- with a 60 s bound and a settled check forced never to succeed (test hook, `B2_TEST` only): must exit 1 with
  "did not settle within 60 s" and leave nothing running.

Results below are from before amendment 1 (kill aimed at 122.5 s); CI reruns the rehearsals under 120 to 140 s on
PR #235.

Results (FACT), GitHub VMs, commit 2e2e315 (the last code change), 3,000 accounts:
| System | Kill landed | Killed | Serve | Settle | Judge | Bound run (60 s, settle forced off) | Left running |
|---|---|---|---|---|---|---|---|
| SNC Profile A, 1,000 ops/s | 122.5 s | snc_server | 0.64 s | 0.84 s | must 3,000, in doubt 4, bad 0 | did not settle within 60 s | none |
| RS-02, 200 ops/s | 121.7 s | restate-server, snc-restate | 4.52 s | 4.56 s | must 3,000, in doubt 8, bad 0 | did not settle within 60 s | none |
| OB-02, 500 ops/s | 122.3 s | postgres, psql | 0.68 s | 0.69 s | must 3,000, in doubt 0, bad 0 | did not settle within 60 s | none |
These are rehearsal numbers on shared VMs at tiny scale, not B2 results.
Each CI run of the `snc-b2`, `restate` and `postgres` jobs repeats them; the job logs carry each JSON line.
The rehearsal aims its first kill as the runner does with no earlier run (creation time 0). On commit e1124dd that
put Restate's kill at 119.3 s, because creating its 3,000 accounts took about 3 s; the run was correctly invalid
(exit 2, nothing left running). The rehearsal now retries with the corrected aim, as the runner does
(`b2.kill_create_s`). On commit 62d72f8 (FACT): RS-02 landed at 119.2 s, then 121.6 s on the corrected retry and
passed (killed restate-server and snc-restate, served 5.84 s, settled 5.87 s, must 3,000, bad 0); the bound run
landed at 118.1 s, then 125.5 s, because Restate's creation of the same 3,000 accounts took about 1.2 s once and
3.3 s the other time. Under the runner's one retry that recovery would end "invalid twice". This is the evidence
for D3. The rehearsal allows two retries and prints every miss.

## Decisions (each with one recommendation)
Status: cody approved D1 and D3 on 2026-12-05 as amendment 1 (A1, A2) and confirmed D2 (I1), recorded in `CRITERIA.md`
and `TRACK_B_B2_Owner_Amendments.md`. Before that, D1 and D3 needed cody's explicit yes (Codex recommended both). D2, D4
and D5 are Codex-accepted recommendations: the runner already behaves as they say (no recovery without a capacity,
reported as not comparable and never a PASS; `pg.py` unchanged; Restate's default backoff). None is an amendment of
CRITERIA.md.
- **D1 Probe minimum (finding 3).** CRITERIA fixes both the window, T = max(120, n_min/(B·R)), and the minimum, n ≥
  n_min, and the frozen clients draw each probe at random with probability B. So T gives n_min probes only on
  average: about half of all bisection steps at 2,500 and of all confirmation runs from 2,500 to 12,500 ops/s fall
  short by chance and are invalid, and a quarter of those points are invalid twice, which is now UNRESOLVED. In the
  breaker's simulation of the strict rule, a system with a true capacity of 20,000 ended at 2,500 (then "below
  2,500", now UNRESOLVED) in 101 of 400 campaigns. The runner applies the strict rule. **Recommendation:** amend the
  invalid rule to "fewer probes than n_min − 3√n_min (527 per step, 2,836 per confirmation)", which chance gives
  about 0.1% of the time; misses stay judged against the actual n. The alternative that keeps the count strict is
  to lengthen T, which is also frozen.
- **D2 Recovery without a capacity (finding 5).** The runner runs no recovery when the capacity is below 2,500 or
  UNRESOLVED, and reports it as not comparable. Then the PASS condition's second leg (settle time no slower than the
  baseline's) cannot be evaluated for that pair. **Recommendation:** confirm "not comparable", and report that leg
  as UNRESOLVED, so PASS for that pair is not available and FAIL can still come from the ratio.
- **D3 Kill timing (finding 6).** "After 120 s of load": the clients report when their load began only in the ack
  log they write at exit, so the kill time comes from the creation time of earlier runs. The runner aims at 122.5 s
  and accepts 120 to 125 s, checked from the ack log; outside it the run is invalid and reruns once.
  If the first attempt lands outside, the retry corrects its aim by the observed error (test). Evidence: Restate's
  creation time varies by about 2 s for 3,000 accounts on a VM (rehearsal above), and by 113 to 127 s for 1M across
  RS configurations on the R640 (TB-S1), so a 5 s window will often miss twice and leave no recovery number.
  **Recommendation:** read "after 120 s" as a minimum: aim at 130 s and accept 120 to 140 s (the first version's
  rule), recording the landed time. APPROVED by cody as A2; the runner now applies it.
- **D4 Outbox client limit (breaker finding 6, unchanged).** `pg.py`, inside the identity hash, kills its client
  after 600 s, so outbox confirmations below about 2,700 ops/s (T = 600 s plus warm-up, drain and creation) cannot
  finish. **Recommendation:** no change now; the outbox screened at 48,921 ops/s. If its bisection lands below
  2,700, stop and bring a re-identified `pg.py` with a longer limit for approval.
- **D5 Restate's retry backoff in the settle time (verifier B, I disagree with changing it).** After the restart,
  credits that failed while Restate was down retry with Restate's default policy, backing off up to about 60 s, and
  that counts in its settle time. The durability check caps the backoff at 1 s, but only to make the mark check
  quick (CRITERIA limitations). **Recommendation:** keep the default for the recovery measurement: RS-02 is
  Restate as configured, and capping the backoff would be an untested tuning change.
- **Runner choices still for Codex:** RC1 bisection by doubling then geometric midpoints to hi/lo ≤ 1.05 (the
  frozen "5% steps" read as 5% resolution); RC2 after a failed confirmation, step down 5% (not below 2,500) and
  confirm three runs there; RC3 the pilot's C3 client-limit rule is not applied to B2 (not in its criteria; at depth
  1,024 it would turn real overload into reruns), issue lateness recorded only. Verdict arithmetic (the ratio, the
  low-rate rule over 0 to 2,500) stays in the result report, not the runner.

## Independent verification after the HOLD (three-way: two verifiers and the author)
Two fresh reviewers were given the code, the frozen criteria and Codex's six requirements, not this document.
Verifier A (verdict logic) and verifier B (recovery and rehearsal), with dispositions:
| Finding | Disposition |
|---|---|
| A1 Identity diff missed `include/` and the bench headers (FACT: a committed header change passed) | FIXED: the diff covers `src`, `include`, `tools`, `CMakeLists.txt`, `bench/*.h`, both clients (checked: a header change is now listed) |
| A2 Binary hashes printed, never checked; a stale build passed | FIXED: identity builds `snc_server` and `net_bench` from the checked tree (exit code checked) before hashing |
| A3 Errors with too few probes were called a harness failure and could end UNRESOLVED | FIXED: errors, rejections, backlog and drain decide before the probe minimum (test) |
| A4 Random probe counts | = D1 |
| A5 Undrained run without a verify line was invalid | FIXED: undrained fails first (test) |
| A6 A judge exception other than OSError/RuntimeError counted as fail | FIXED: any judge exception is invalid |
| A7 Freeze argument read as a git option | FIXED: `--end-of-options` |
| A8 Torn line with non-UTF-8 bytes stopped every session | FIXED: trimmed in bytes (test) |
| A9 Identity tests miss non-repo, missing binaries | checked by hand by the verifier, all fail closed; not added |
| A10 UNRESOLVED decided on capacity, not the B2 verdict | KEPT, conservative: the runner sees one system; the report applies the rule to the verdict |
| B1 `restate.py`/`pg.py` give up starting after 120/300 s, under the 600 s bound | FIXED as invalid (a harness limit), not a recovery fail; the files are identity-hashed and unchanged. Backoff part = D5 |
| B2 A failed worker start could leak the postmaster | FIXED: stopped on any error |
| B3 Kill time estimated with ±2.5 s slack | retry self-corrects its aim (test); tolerance = D3 |
| B4 Rehearsal never exercised the settle bound | FIXED: the bound run forces the settle branch |
| B5 `kill_ns` taken before the kill loop | FIXED: after it (strict) |
| B6 Stale comment | FIXED |
| B7 Victims signalled, not confirmed dead | FIXED: still alive 1 s after SIGKILL makes the run invalid |
| B8 Host-wide leftover check | KEPT: it compares against the processes running before; a concurrent unrelated run fails it, which is safe |
| B9 SNC restart crash waited 600 s; harness `SystemExit` scored as fail | FIXED: a dead server is "did not serve" at once; start errors are invalid. Stop without timeout, `restate.py` 3600 s load cap: kept (identity-hashed or harmless) |
| B10 First operation taken from thread 0 | FIXED: the minimum send time |

## Breaker review (2026-12-05)
An independent reviewer tried to break the runner and card: resume and split, discarded runs, settlement
measurement, bisection arithmetic, recovery, the card's shell. 13 findings, checked and handled:
| # | Finding | Now |
|---|---|---|
| 1 | Random probe counts make about half the runs at the minimum invalid | strict counts kept; decision D1 |
| 2 | An undrained run was judged invalid (its verify line says FAILED) and could pass on its rerun | fixed: undrained fails (test) |
| 3 | C3 turns overload into invalid runs | fixed: C3 not applied to B2 (RC3, for Codex) |
| 4 | A flush/FUA sample of 0 was bypassed by the next session | fixed: every later session stops (test) |
| 5 | SIGTERM left Restate's server and SDK running (they start in their own session) | fixed: the whole process tree is killed (test) |
| 6 | `pg.py` caps the client at 600 s, so outbox confirmations below about 2,700 ops/s (T = 600 plus warm-up, drain, creation) are cut off and count invalid | **UNRESOLVED**: `pg.py` is in the identity hash; changing it needs re-identification of OB-02. Matters only if the outbox's capacity is below about 2,700, which its 48,921 ops/s screen makes unlikely (INF) |
| 7 | The 5% step-down from just above 2,500 skipped 2,500 | fixed: it confirms at 2,500 (test) |
| 8 | A torn last line of `runs.jsonl` broke every later session; no fsync | fixed: cut off and rerun; each line fsynced; any other error ends the session with a status line (test) |
| 9 | Recovery: an error while stopping after a passed judge, or a server start giving up, was mislabelled | fixed: a stop error is reported apart; a start that gives up is "did not serve" (a fail) |
| 10 | The recovery run was budgeted as 120 s | fixed: 820 s plus creation |
| 11 | The card's push could commit on `main` after a failed earlier push | fixed: one chained block, `checkout -B`, prints `PUSHED` |
| 12 | Debit p99 read the overall latency line on SNC | fixed (reported only) |
| 13 | The card's process check missed scripts run by absolute path | fixed |

What held up (breaker): no plan loops or repeats a decided rate (2,000 random verdict mixes); resuming matches an
uninterrupted session; invalid counting per repetition; parsing of both clients, skipped probes not double
counted; recovery clocks, victim selection (clients and wrapper spared; PostgreSQL backends and outbox workers
killed), the kill-window check; `root_prep.sh`.

## Disprove attempts so far
- SIGTERM during a run killed the whole run's process group and recorded nothing (test). An earlier handler
  deadlocked in a nested wait; fixed.
- The first end-to-end cloud run (before the HOLD fixes) without a sampler failed closed as designed; with a fake
  sampler the full sequence ran under rules since changed (C3, recovery at 2,000, kill at 130 s). It proved the
  plumbing, not any capacity.
- Recovery end to end: done for SNC, RS-02 and OB-02 on GitHub VMs (see "Recovery rehearsals").
- Not yet tried: the SNC blktrace path on real hardware (gate O1, at SNC's first R640 run).
