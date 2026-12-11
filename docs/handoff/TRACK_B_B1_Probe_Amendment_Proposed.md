# Amendment A3: B1 probe minimums

**APPROVED by cody on 2026-12-11 at 04:39 UTC** ("Yes, I approve A3."; `TRACK_B_B1_Owner_Amendment_A3.md`). The text
below is the proposal as cody approved it, unchanged.

Codex's review of 2026-12-11 (B1-C, `TRACK_B_TBS3_B1_Codex_Review.md`) asks that the B1 probe-minimum rule be decided
before the first counted run, and that any change be its own owner-approved amendment. B2's amendment A1 does not
apply to B1. This document proposes A3 for B1 alone. **It takes effect only on cody's explicit yes.** Until then
`bench/b1.py` keeps the frozen minimums of 600 and 3,000.

## 1. The problem, on B1's own numbers
- **The rule.** At 20% transfers, B = 0.2% of operations are probed. A 120 s bisection step needs at least 600
  probes, and a confirmation run needs at least 3,000 (`CRITERIA.md`, Shared). The window rule
  T = max(120, 3,000 / (0.002 R)) makes the expected count exactly the minimum:
  - at the 2,500 ops/s floor step, where 0.002 × 2,500 × 120 = 600;
  - at every confirmation rate up to 12,500 ops/s, where the window stretches to give 3,000.
- **By chance alone** (each transfer is probed at random, so the count is close to Poisson), a count falls below
  its expected value about half the time:

  | Run | Expected n | Frozen minimum | P(invalid), frozen | 3-sigma minimum | P(invalid), 3-sigma |
  |---|---|---|---|---|---|
  | bisection step at 2,500 ops/s | 600 | 600 | 0.50 | 527 | 0.001 |
  | bisection step at 5,000 ops/s or more | ≥ 1,200 | 600 | < 0.001 | 527 | < 0.001 |
  | confirmation at ≤ 12,500 ops/s | 3,000 | 3,000 | 0.50 | 2,836 | 0.001 |
  | confirmation at ≥ 15,000 ops/s | ≥ 3,600 | 3,000 | < 0.001 | 2,836 | < 0.001 |

- **FACT: the draw is fixed, so a rerun repeats it.** The clients seed each thread's generator with a constant
  (`net_bench.cpp:908`, `t.rng.seed(4321 + i)`), so the probe count is a fixed function of the client, rate, window
  and thread count. It does not depend on the host, the server or the number of accounts:
  - B2 SNC at 2,500 ops/s drew 628 probes on the R640 with 1M accounts and 628 in a cloud container with 3,000
    accounts (2026-12-11);
  - B2's reruns drew identical counts (SNC 9,416 in all three confirmations at 39,132; the outbox 1,745 twice at
    7,071; 2,476 twice at 10,000);
  - B1 at 20% and 2,500 ops/s drew 582 probes for SNC on a GitHub VM and again in a cloud container, and 586 for
    PostgreSQL on a GitHub VM.
- **Consequence under the frozen minimum (INF, from the facts above).** Both 20% searches start at the 2,500 floor
  step, where they draw 582 and 586 probes. That is fewer than 600, so the step is invalid. Its rerun draws the same
  count and is invalid again, and twice invalid counts as failing. A failure at the floor whose passing would change
  the result is UNRESOLVED. So both 20% searches end UNRESOLVED at their first step, whatever the latencies and
  misses are. A confirmation rate at or below 12,500 ops/s would likewise be permanently invalid for about half of
  the possible rates.
- The 0% point has no probes and is not affected.

## 2. Proposed text (A3, B1 only)
| | Frozen text | A3 |
|---|---|---|
| Where | Shared: Bisection "≥ 600 probes"; Probe minimum "n_min = 3,000 per confirmation run", as applied to B1 | the same, B1 only |
| Rule | a run with n below the minimum is invalid | a B1 run is invalid for too few probes only below n_min − 3√n_min: **527** per 120 s bisection step and **2,836** per confirmation run |

Unchanged by A3:
- B = 0.2%, f = 1% of transfers, pseudo-random selection with the clients' fixed seeds;
- the window T = max(120 s, 3,000 / (B·R)), capped at 600 s, still computed with 3,000;
- misses are judged against the actual n: pass iff misses ≤ floor(0.01 n);
- the settlement SLO of 2 ms, the grace g = 200 µs, the read and deposit SLOs of 1 ms;
- the other probe-validity checks: more than 1% skipped, or probe reads more than 5% from B, is invalid;
- every PASS, NARROW and FAIL threshold, the PostgreSQL NARROW ceiling, and B2 and its amendments.

The numbers equal A1's because B1 and B2 share B, the floor and n_min. A3 is still a separate decision, on B1's own
evidence above.

## 3. What A3 would not fix: the 5% budget band (no change proposed)
The frozen check "probe reads more than 5% away from B" is now enforced by the runner (B1-D). By chance, a count
falls outside ±5% with probability 0.21 at an expected 600, 0.08 at 1,200, 0.014 at 2,400 and below 0.003 from
3,600. The draws measured so far are all inside the band: SNC 582 (−3.0%), 1,204 (+0.3%) and 2,455 (+2.3%) at
2,500, 5,000 and 10,000 ops/s; PostgreSQL 586 (−2.3%) at 2,500. Higher bisection rates expect more than 3,600. The
remaining exposure is a confirmation rate at or below 12,500 ops/s (about 0.006 per rate), which is not expected
(INF: B2's SNC capacity was 39,132 with all transfers, and PostgreSQL screened at 60,606 at this point). No change is
proposed. If a band failure did occur, it would be reported as such.

## 4. If cody says yes
- `CRITERIA.md`, "Amendments after the freeze": an A3 row with the text above and the date of cody's yes. The
  original freeze record stays.
- `bench/b1.py`: `STEP_MIN, CONFIRM_MIN = 527, 2836`, and a test that 527 is valid and 526 invalid.
- Card TB-B1 rev 3 names A3. Codex verifies before any 20% search.

If cody says no, the frozen minimums stay. Both 20% searches would then end UNRESOLVED at the floor step, for the
reason above. In that case it is better not to spend R640 time on them.

## 5. Recommendation
Yes to A3. It keeps every SLO and the actual-sample miss rule. It only stops a fixed probe draw that is a few
percent under an exact minimum from voiding a search.
