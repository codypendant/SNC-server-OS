# Track B B2: runner and card for Codex review (readiness before any decisive run)

Status: FOR REVIEW. Nothing here has run on the R640. The decisive B2 runs start only after Codex's review and cody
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
| `tests/test_b2.py` | 20 checks with a fake load: bisection, confirmations, step-down (and its clamp at 2,500), invalid once/twice, undrained = fail, probe-count tolerance, floor, recovery, pause and resume to the same result, a torn `runs.jsonl` line, SIGTERM (servers in their own session included), the flush/FUA gate on resume, fail-closed starts |
| `.github/workflows/durability.yml` job `snc-b2` | Runs the test, then dm-log-writes (20 marks, `write_cache` write back, `fua` 0) against `b2_snc.py`, so the wrapper that runs SNC on the R640 is the one qualified. The device is 2 GiB: Profile A preallocates about 1.1 GiB of WAL for 8 shards, and the first CI run on 1 GiB failed with ENOSPC (FACT, reproduced on a loop device) |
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
Closed (FACT unless marked):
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

Open, before the decisive runs:
| Gate | State |
|---|---|
| O1 SNC flush/FUA (per configuration) | Not taken yet. CRITERIA takes it "at that configuration's first R640 run": the sampler starts 20 s into SNC's first B2 run and the runner stops the session (`INCOMPLETE`, nothing judged) if the sample has no flush or FUA request |
| O2 SNC durability in the B2 wrapper | The new CI job `snc-b2` (this PR). Earlier SNC qualification (#190) ran `net_bench` directly |
| O3 Codex review of the RCs below | needed before the card is handed over |
| O4 Zipf 0.99 point and the Restate SDK-on-spare-cores sensitivity run | reported-only items in plan 4.3; NOT in this runner. Proposal: a separate short card after the gated runs, so they cannot affect the gated sequence |
| O5 R640 SSD power-loss protection | UNVERIFIED (carried limitation), unchanged |
| O6 TB-1 | recorded INCOMPLETE (Codex 2026-12-04). It showed Restate missing every probe at 2,500 ops/s in its configuration then; B2 decides that for RS-02 under these rules |

## Runner choices for Codex (RC)
1. **Bisection.** CRITERIA: "5% steps; 120 s; ≥ 600 probes". Runner: start at 2,500, double while steps pass,
   then geometric midpoints until hi/lo ≤ 1.05; capacity candidate = lo. A fail at 2,500 ends the search: "below
   2,500". Alternative reading: fixed +5% steps from 2,500 (many more runs at higher rates).
2. **Confirmation fail.** Three runs at lo with T from the window rule. If one fails, step down 5% (floor(c/1.05))
   and confirm three there, down to 2,500 (a step that would go below 2,500 confirms at 2,500); none confirming gives "below 2,500".
3. **Invalid.** No parsable result, a failed conservation check on a drained run, or too few probes (RC7); rerun
   once, twice invalid is a fail marked "invalid twice" so the report can apply the UNRESOLVED rule. A run that did
   not drain fails (CRITERIA, warm-up and drain), even though the clients then also report the conservation check
   as failed. The pilot's C3 client-limit rule is NOT applied: it is not in the B2 criteria, and at depth 1,024 a
   server that falls behind drives client issue lateness over 1 ms, so C3 would turn real overload into reruns.
   Issue lateness is recorded for every run.
4. **Recovery rate.** 80% of the capacity; for a system below 2,500, 80% of 2,500 (2,000), since its own capacity is
   not measured. Alternative: report recovery as not measured for that system.
5. **Recovery timing.** The load window is 150 s; the kill aims at 130 s after the first operation and must land
   120 to 140 s after it (checked from the ack log, else invalid). The restart begins after the client exits (its
   window and drain against dead servers); "time to serve" and "time to settle" are measured from the restart.
   Settled: SNC `emits_now` 0 on every shard in two GAUGES samples in a row; Restate no invocation pending; outbox
   table empty. Bound 600 s, else the recovery fails. Then every account is judged against the ack log.
6. **Verdict arithmetic** (ratio, low-rate "holds over 0 to 2,500", UNRESOLVED) is applied in the result report, not
   by the runner; the runner records each run's measures and verdict.
7. **Probe minimum.** Probes are drawn at random (B = 0.2% per transfer, client code frozen), and the window rule
   gives exactly n_min on average at every rate from 2,500 to 12,500 (and 600 for a 120 s step at 2,500), so about
   half of all such runs fall below the minimum by chance. Read strictly, that makes about half the runs invalid:
   the breaker's Monte Carlo with the strict rule ended "below 2,500" in 101 of 400 sessions of a system whose true
   capacity is 20,000. The runner treats the minimum as the design count and calls a run invalid only when its
   count is more than 3 sigma short (fewer than 527 of 600, 2,836 of 3,000), which chance alone gives about 0.1% of
   the time. Misses are still judged against the actual n. Codex to accept this or rule otherwise.

## Breaker review (2026-12-05)
An independent reviewer tried to break the runner and card: resume and split, discarded runs, settlement
measurement, bisection arithmetic, recovery, the card's shell. 13 findings, checked and handled:
| # | Finding | Now |
|---|---|---|
| 1 | Random probe counts make about half the runs at the minimum invalid | RC7 above (3 sigma); for Codex |
| 2 | An undrained run was judged invalid (its verify line says FAILED) and could pass on its rerun | fixed: undrained fails (test) |
| 3 | C3 turns overload into invalid runs | fixed: C3 dropped for B2 (RC3) |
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
killed), the 120 to 140 s check; `root_prep.sh`.

## Disprove attempts so far
- SIGTERM during a run killed the whole run's process group and recorded nothing (test). An earlier handler
  deadlocked in a nested wait; fixed.
- The first end-to-end cloud run without a sampler failed closed as designed; with a fake sampler the full sequence
  ran (2,500 invalid by C3 twice on the small VM, under the C3 rule since dropped; then recovery at 2,000: killed at 130.0 s, served 0.95 s, settled
  1.15 s, judge passed). INF: the cloud host proves the plumbing, not any capacity.
- Not yet tried: a recovery run of Restate or the outbox end to end on a VM (only SNC's), and the SNC blktrace path
  on real hardware.
