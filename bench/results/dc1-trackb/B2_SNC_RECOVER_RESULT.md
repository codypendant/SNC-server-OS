# B2 result: SNC Profile A recovery, replacement measurement (Session B)

Card `docs/r640/TB_B2_SNC_RECOVER.md` (TB-B2-SR rev 5, merged with PR #240 as a57c455), run at 3cfcb2d on
2026-12-07, session `dc1-b2-snc-recover-s20261207T0048`. cody authorized it after Codex's final review of PR #240
(`docs/handoff/TRACK_B_B2_Codex_PR240_Final_Review.md`). Evidence: branch `r640-dc1-b2-snc-recover` (87ce7c1), copied
unchanged to `bench/results/dc1-trackb/b2-r640-snc-recover/`. This measurement replaces the two harness-invalid
recovery attempts (run018 and run019 in `B2_SNC_RESULT.md`), which stay as recorded.

## Result: SNC recovered, served and settled within the bound, and the judge passed
`a1.txt`:
```
{"recovery": "settled", "rate": 31305, "loaded_s": 130.0, "create_s": null, "killed": ["snc_server"], "serve_s": 1.54, "settle_s": 1.745}
{"mark_ns": 408170410768, "mark_window_us": 0, "accounts": 1000000, "exist": 1000000, "must": 1000000, "in_doubt": 70, "reads": 2, "removed": 0, "seen": 0, "seen_above_start": 0, "seen_above_acked": 0, "seen_bad": 0, "bad": 0, "first": []}
exit 0
```
| Measure | Value |
|---|---|
| Offered rate | 31,305 ops/s, 80% of the confirmed capacity 39,132 ops/s |
| Kill | `SIGKILL` of `snc_server` (the system's only process) 130.0 s after the first operation; window 120 to 140 s (A2) |
| Serve again | 1.54 s after the restart (bound 600 s) |
| Settled | 1.745 s after the restart: `emits_now` 0 on all 8 shards in two samples in a row (bound 600 s) |
| Judge | 1,000,000 accounts, all exist and all must exist; 70 accounts in doubt, each within its bounds; money conserved; 0 bad |
| Attempts | 1 (valid, so step 5 launched no attempt 2) |

- FACT: exit 0 means the runner's three conditions held: served within 600 s, settled within 600 s, judge passed
  (`bench/b2_recover.py`).
- FACT: the judge read every account three times (the first read for the seen check, then two equal reads). The
  server log's `total: requests 3000001` is exactly that plus the one serving probe, with no overload. The originals
  stopped at 256,001 requests; the corrected bound (#240) let the reads finish.
- FACT: the ack log has 5,071,597 lines (1,000,000 creates plus about 4.07M transfers in 130 s, about 31,300 per
  second). The load client's only output is `recv: Connection reset by peer`, expected after the kill.
- FACT: the recovered server replayed the WAL and checkpointed 1,000,000 objects (`a1.server.log`).
- Limit (FACT): recovery runs send no settlement probes (the runner removes them), so `seen` is 0 and the seen check
  has nothing to compare. Correctness rests on the ack-log bounds and conservation, as the frozen design intends.
- Serve and settle are close to the originals' (1.99 and 1.72 s; 2.20 and 1.92 s), which were measured before
  their judge failed. INF: the server's recovery behaviour did not change; only the judge did.

## Validity checks
- FACT, identity (step 3, `identity.json` vs `original-identity.json`): only `commit` differs (3cfcb2d vs 5d760be).
  The `snc_server` and `net_bench` hashes, Profile A, `b2.py`, `b2_snc.py` and `pilot_plan.json` are the same;
  `changed since freeze` is empty and `dirty` is false. The card's source-diff check allowed only
  `bench/durability/snc.py` to differ from 5d760be.
- FACT, scripts: `scripts.sha256` matches main at 3cfcb2d (checked here with `sha256sum -c`).
- FACT, host: kernel 6.8.0-151-generic, 72 CPUs `performance`, `numa_balancing 0`; idle baseline 1 queued, 0 flush
  or FUA.
- FACT, root: `sudo.txt` shows the passwordless rule for `bench/root_prep.sh` only, as cody decided.
- FACT, evidence copies: `a1.server.log` and `a1.load.txt` match their sha256 in `a1.files.sha256`, which also
  lists every file of the data directory and the ack log. Raw files stay on the R640 under
  `/srv/snc-data/dc1-b2-snc-recover/a1` until the end-of-campaign archive step (`docs/r640/README.md`, Raw evidence).
- FACT, original unchanged: step 6 printed `ORIGINAL UNCHANGED` (163 files, `sha256sum -c` plus a file-list
  compare on the host). Checked again here: the 45 manifest files that are also on branch `r640-dc1-b2-snc` match
  it, and that branch is still at 0d4c9e90.

## Deviation: progress polling
The R640 Claude's harness blocked the card's long `sleep` while waiting for attempt 1. Instead it ran the card's
`date -u; tail -n 3 .../a1.txt` from a monitor every 2 minutes; the `exit 0` line appeared at the 00:56:11 UTC poll.
- FACT: the attempt ran detached (`setsid nohup`). The kill time, serve, settle and judge are all measured inside
  `b2_recover.py` and do not depend on when anyone looks. The kill landed at 130.0 s.
- FACT: step 5's decision needs `exit` in `a1.txt`, so it could not run early; it found attempt 1 valid.
- INF: one `tail` every 2 minutes is negligible load next to the run.
- UNRESOLVED: whether the step-4 block's trailing `sleep 300; tail` ran as written. The launch line is the card's
  (the output format, aim and exit line match), but the exact text of that block as run is only in the R640
  session.
- Assessment: no effect on validity.

## Status
Under the frozen rules and amendment 1, SNC's B2 recovery is measured and correct at 80% of its capacity. Codex
accepted the measurement and the polling deviation (2026-12-07, `docs/handoff/TRACK_B_B2_Codex_PR244_Review.md`).
Both B2 pair verdicts are **UNRESOLVED** by Codex's ruling on I1: the capacity advantage is established (at least
15.6x vs RS-02, at least 3.9x vs OB-02), but neither baseline has a recovery time to compare.
