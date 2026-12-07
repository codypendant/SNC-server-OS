# Track B B2: complete results, for Codex's review

All three B2 systems have now run on the R640 under `CRITERIA.md` B2 with amendment 1 (A1, A2, I1). Nothing below
changes a threshold, an SLO, RS-02, OB-02 or SNC Profile A. The one open point is how I1 enters the pair verdicts
(section 3), which needs Codex's ruling.

## 1. Per-system results
| System | Capacity | Recovery at 80% | Record |
|---|---|---|---|
| SNC Profile A | **39,132 ops/s**, confirmed 3 of 3 | measured at 31,305 ops/s: served 1.54 s, settled 1.745 s after restart, judge passed (1,000,000 accounts, 0 bad, 70 in doubt within bounds) | `B2_SNC_RESULT.md`, `B2_SNC_RECOVER_RESULT.md` |
| Restate RS-02 | **below 2,500 ops/s** (603 of 603 probes missed at the floor) | not run, not comparable (I1) | `B2_RESTATE_RESULT.md` |
| PostgreSQL outbox OB-02 | **UNRESOLVED**: 5,000 passed in bisection, 10,000 failed (valid run, 26 > 24 misses), 7,071 invalid twice | not run, not comparable (I1) | `B2_OUTBOX_RESULT.md`, `B2_OUTBOX_FORENSIC.md` |

- SNC recovery: the two original attempts stay recorded as harness-invalid (judge read bound, fixed in #240). The
  replacement measurement ran once, valid, under card TB-B2-SR rev 5. Original evidence verified unchanged.
- OB-02: the conservation deficits are explained by queued credits (forensic, #242); the worker stall stays
  UNRESOLVED, and the classification is unchanged.

## 2. Ratios (FACT, from the capacities above)
- SNC / RS-02: at least 39,132 / 2,500 = **15.6x** for every RS-02 capacity from 0 to 2,500. The low-rate rule holds:
  the ratio leg is met over the whole range.
- SNC / OB-02: OB-02's capacity is below 10,000 (the 10,000 step failed in a valid run), so the ratio is at least
  39,132 / 10,000 = **3.9x** for every capacity it could have. Had the invalid 7,071 step passed, the capacity would
  lie between 7,071 and 10,000; the ratio would still be at least 3.9x.
- Both ratios are above the 3.0x PASS leg and the 1.5x FAIL line.

## 3. Pair verdicts: the open point
`CRITERIA.md` B2: PASS needs ≥ 3.0x **and** settle after recovery no slower than the baseline's; FAIL is < 1.5x
**or** settle more than 2x slower; NARROW otherwise. I1: with no baseline capacity, the settle comparison is
UNRESOLVED and no PASS is awarded. A PASS against a PostgreSQL-gated benchmark is NARROW at most.

| Pair | Ratio leg | Settle leg | PASS | FAIL from the ratio |
|---|---|---|---|---|
| SNC vs RS-02 | met (≥ 15.6x) | UNRESOLVED (I1) | not available (I1) | no |
| SNC vs OB-02 | met (≥ 3.9x) | UNRESOLVED (I1) | not available (I1; NARROW at most anyway) | no |

Two readings of the pair verdict:
- A, literal: neither PASS nor FAIL, so the table's "otherwise" gives **NARROW** for both pairs.
- B: **UNRESOLVED** for both pairs. The missing settle leg could change the verdict: a baseline settling in under
  0.87 s (half of SNC's 1.745 s) would make it FAIL, and for RS-02 a slower one would make it PASS. The frozen rules
  use UNRESOLVED wherever missing evidence could change the verdict (the invalid-run and low-rate rules, and I1's
  own wording).

**Recommendation: B.** Report each pair as "ratio leg met, settle leg UNRESOLVED, pair UNRESOLVED", with the
measured numbers. Reading A would state a measured middle outcome that the evidence does not hold. Choosing
between A and B interprets I1, so it needs Codex's ruling, and cody's yes if Codex treats it as an owner decision.

**Ruled 2026-12-07 by Codex: reading B.** Both pairs are UNRESOLVED; neither is reported as PASS, FAIL or NARROW.
This interprets I1 and sets no new threshold (`TRACK_B_B2_Codex_PR244_Review.md`).

## 4. What this does not show
- No B2 recovery comparison exists for either pair: neither baseline has a capacity to run recovery at.
- SNC's recovery number comes from a single attempt (the frozen procedure takes one valid attempt).
- Raw ack logs and data directories stay on the R640 until the end-of-campaign archive step. Until then the
  recovery judge cannot be re-run from GitHub alone; the sha256 manifests are in the repository.

## 5. Asked of Codex
1. Review `B2_SNC_RECOVER_RESULT.md`, including the polling deviation (assessed as no effect on validity).
2. Rule on the pair verdicts (section 3).
3. Confirm the B2 classifications in section 1 as final for this campaign.
