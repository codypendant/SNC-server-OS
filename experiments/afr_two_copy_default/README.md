# Does the default sync pair acknowledge writes on one copy?

Evidence for `docs/AFR_TWO_COPY_DEFAULT.md`. Run on main at `f756aeb` (2026-12-27), C++ Release build, in a cloud
container. Real processes: `tests/test_health.py`'s `Pair` (sync pair, 2 shards per node, durable, three replicated
witnesses) with its `--replica-timeout-ms 500` removed, so `default` means the flag is on no command line; the static
cases start their own pair with a lone lease witness. One node is SIGKILLed, then deposits are sent. Each is one request on
one connection, kept open to the end of the run; only one refused with `E_STALE` is sent again.

| `repro.py` | Case | Result, 3 of 3 each |
|---|---|---|
| `standby default` | witness pair, standby killed | OK on one copy after 2.0 s |
| `standby 0` | control | no OK in 12 s; the held request answers OK once the standby is back; every read `E_STALE` until then |
| `failover default` | witness pair, primary killed, standby promoted | OK on one copy 2.0 s after the promotion |
| `failover 0` | control | no OK in 12 s; the held request answers OK once the old primary has rejoined |
| `failover-n default`, `failover-n 0` | the same, standby started without `--replica-of` | OK on one copy at once; STATUS says `degraded=0` |
| `resume default` | both killed, primary restarted with `--resume-single-copy` | OK on one copy after 2.0 s |
| `resume 0` | control | no OK in 12 s; OK once the standby is back |
| `standby default/0`, `failover 0/default` | the surviving node at the default, the other at 0 | OK on one copy after 2.0 s |
| `standby 0/default`, `failover default/0` | the surviving node at 0, the other at the default | no OK in 12 s |
| `static default` | `--replica-of` without `--witness` | refuses to start, exit 2 |
| `static-opt default` | static with `--accept-acked-write-loss` | OK on one copy after 2.0 s |
| `static 0` | control, the supported static pair | no OK in 12 s |

In every witness case the final balance is the start plus one per OK. `output.txt` holds these 45 runs.
`output_prototype.txt` holds 12 runs (`standby`, `failover`, `resume`, `failover-n`, 3 each) on a scratch build with the
change of `docs/AFR_TWO_COPY_DEFAULT.md` section 5, which is not in this repository.

From the repository root, after building `build/`; about 30 s a run:

    python3 experiments/afr_two_copy_default/repro.py standby default
