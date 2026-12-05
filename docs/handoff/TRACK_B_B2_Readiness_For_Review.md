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
| `tests/test_b2.py` | 15 checks with a fake load: bisection, confirmations, step-down, invalid once/twice, C3, floor, recovery, pause and resume to the same result, SIGTERM, fail-closed starts |
| `.github/workflows/durability.yml` job `snc-b2` | Runs the test, then dm-log-writes (20 marks, `write_cache` write back, `fua` 0) against `b2_snc.py`, so the wrapper that runs SNC on the R640 is the one qualified |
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
   and confirm three there, down to 2,500; none confirming gives "below 2,500".
3. **Invalid.** No parsable result, too few probes, or a failed conservation check; rerun once, twice invalid is a
   fail marked "invalid twice" so the report can apply the UNRESOLVED rule. C3 (pilot rule, `bench/pilot.py`): a
   failed run with no error or rejection and client issue lateness p99 over 1 ms is invalid. C3 is not in the B2
   table of CRITERIA; Codex to keep or drop it.
4. **Recovery rate.** 80% of the capacity; for a system below 2,500, 80% of 2,500 (2,000), since its own capacity is
   not measured. Alternative: report recovery as not measured for that system.
5. **Recovery timing.** The load window is 150 s; the kill aims at 130 s after the first operation and must land
   120 to 140 s after it (checked from the ack log, else invalid). The restart begins after the client exits (its
   window and drain against dead servers); "time to serve" and "time to settle" are measured from the restart.
   Settled: SNC `emits_now` 0 on every shard in two GAUGES samples in a row; Restate no invocation pending; outbox
   table empty. Bound 600 s, else the recovery fails. Then every account is judged against the ack log.
6. **Verdict arithmetic** (ratio, low-rate "holds over 0 to 2,500", UNRESOLVED) is applied in the result report, not
   by the runner; the runner records each run's measures and verdict.

## Disprove attempts so far
- SIGTERM during a run killed the whole run's process group and recorded nothing (test). An earlier handler
  deadlocked in a nested wait; fixed.
- The first end-to-end cloud run without a sampler failed closed as designed; with a fake sampler the full sequence
  ran (2,500 invalid by C3 twice on the small VM, then recovery at 2,000: killed at 130.0 s, served 0.95 s, settled
  1.15 s, judge passed). INF: the cloud host proves the plumbing, not any capacity.
- Not yet tried: a recovery run of Restate or the outbox end to end on a VM (only SNC's), and the SNC blktrace path
  on real hardware.
