# AFR-R-56: a restarted primary discards its standby's newer copy (reproduction)

Evidence for `docs/AFR_RESTART_YIELD_DESIGN.md` section 2. Run on main at `ce9e440` (2026-12-26), C++ Release build,
in a cloud container (kernel 6.18). Real processes: `tests/test_health.py`'s `Pair` (sync pair, 2 shards per node,
durable, three replicated witnesses, lease authority).

| Script | Case | Result |
|---|---|---|
| `case3.py 1` | primary SIGKILLed, its newest flush block zeroed, restarted before failover (20 s) | 3 of 3: primary keeps term 0, calls the standby diverged ("reseed it"), runs alone, acknowledges a new deposit on 1008: acknowledged deposit 8 lost, LSN 8 reused |
| `case3.py 0` | control, no damage | 1 of 1: balance 1009, READY kept |
| `reverse.py 1` | primary SIGKILLed for good; standby SIGKILLed, its newest flush block zeroed, restarted, promoted | 3 of 3: promoted to term 1, the last acknowledged CREATE answers `E_NOT_FOUND`; 200 of 200 further creates answer OK, none mints its ID again |
| `reverse.py 0` | control | 1 of 1: the CREATE is present |
| `b16_rate.py 10` | primary SIGKILLed after 2 s of all-write `net_bench`, no damage, restarted | 0 of 10 runs left the standby ahead (exploratory, an observation, not a bound; no process-kill mechanism is established, see the design 2.3) |

Outputs: `output_case3.txt`, `output_reverse.txt`, `output_b16.txt` (temporary paths masked).

**After the fix (main `797ce844`, 2026-12-27, S1-S3 merged; `output_after_s3.txt`):**

| Script | Result |
|---|---|
| `case3.py 1` | 3 of 3: the restarted primary exits 9 ("standby ahead on shard 0 at LSN 9 ... yielding to it") and serves nothing. The script then stops at its own wait for a port; the standby's promotion with the deposit is `tests/test_restart_yield.py` y16 |
| `case3.py 0` | 1 of 1: balance 1009, READY kept |
| `reverse.py 1` | 3 of 3: not promoted, record unchanged (term 0) |
| `reverse.py 0` | 1 of 1: not promoted either. Any restarted standby is unproven until a primary of its term proves it (P6a), damaged or not |
| `restore_b.py` | 3 of 3 (`output_restore_b.txt`): the operator restore of `docs/REPLICATION.md` ("Restart yield and promotion proof", runbook) keeps every acknowledged write when the standby is ahead and nobody is promoted |

Run from the repository root after building `build/` (README); each run takes about 30-60 s:

    python3 experiments/afr_restart_yield/case3.py 1      # or 0 for the control
    python3 experiments/afr_restart_yield/reverse.py 1
    python3 experiments/afr_restart_yield/b16_rate.py 10

`SNC_BUILD` selects another build directory. The scripts reuse `experiments/afr_r41_r45/lib.py` for the client wire.
