# Does the default sync pair acknowledge writes on one copy?

Evidence for `docs/AFR_TWO_COPY_DEFAULT.md`. Run on main at `f756aeb` (2026-12-27), C++ Release build, in a cloud
container. Real processes: `tests/test_health.py`'s `Pair` (sync pair, 2 shards per node, durable, three replicated
witnesses) with its `--replica-timeout-ms 500` removed, so `default` means the flag is on no command line; the static
cases start their own pair with a lone lease witness. One node is SIGKILLed, then deposits are sent for up to 12 s.

| `repro.py` | Case | Result, 3 of 3 each |
|---|---|---|
| `standby default` | witness pair, standby killed | OK on one copy after 2.0-2.1 s |
| `standby 0` | control | no OK in 12 s; OK once the standby is back |
| `failover default` | witness pair, primary killed, standby promoted | OK on one copy 2.0 s after the promotion |
| `failover 0` | control | no OK in 12 s; OK once the old primary has rejoined |
| `failover-n default` | the same, standby started without `--replica-of` | OK on one copy at once; STATUS says `degraded=0` |
| `failover-n 0` | timeout 0 does not help here | OK on one copy at once; STATUS says `degraded=0` |
| `static default` | `--replica-of` without `--witness` | refuses to start, exit 2 |
| `static-opt default` | static with `--accept-acked-write-loss` | OK on one copy after 2.0 s |
| `static 0` | control, the supported static pair | no OK in 12 s |

`output.txt` holds all 27 runs. `output_prototype.txt` holds one run each of three cases on a scratch build with the
change of section 5 (not in this repository).

From the repository root, after building `build/`; about 30 s a run:

    python3 experiments/afr_two_copy_default/repro.py standby default
