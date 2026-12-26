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
| `b16_rate.py 10` | primary SIGKILLed after 2 s of all-write `net_bench`, no damage, restarted | 0 of 10 runs left the standby ahead (exploratory, an observation, not a bound: a kill between ship and local write issue can still reach it, see the design 2.3) |

Outputs: `output_case3.txt`, `output_reverse.txt`, `output_b16.txt` (temporary paths masked).

Run from the repository root after building `build/` (README); each run takes about 30-60 s:

    python3 experiments/afr_restart_yield/case3.py 1      # or 0 for the control
    python3 experiments/afr_restart_yield/reverse.py 1
    python3 experiments/afr_restart_yield/b16_rate.py 10

`SNC_BUILD` selects another build directory. The scripts reuse `experiments/afr_r41_r45/lib.py` for the client wire.
