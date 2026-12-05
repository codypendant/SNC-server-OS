# TB-S1 result: R640 Restate tuning screens RS-01..RS-12

Card `docs/r640/TB_SCREEN_RESTATE.md`, run 2026-12-04 23:26 to 2026-12-05 00:03 UTC at 4af24a4 (#226), kernel
6.8.0-151-generic. Evidence: branch `r640-dc1-screen-rs` (b4b6ea0), `bench/results/dc1-trackb/screen-r640-rs/`, 92 MB
(mostly the 12 server logs). Screens decide nothing about B2 or its SLOs.

## Result: COMPLETE
`status.txt` ends `COMPLETE`, `runner exit 0`. All 12 loads exited 0; no `screen none`; nothing stopped the runner.

| ID | conns | partitions | RocksDB memory | screen ops/s | flush or FUA in 10 s | of which `jbd2` |
|---|---|---|---|---|---|---|
| RS-01 | 64 | 24 | 2 GiB | 3,699 | 7,057 | 7,017 |
| RS-02 | 64 | 24 | 8 GiB | **3,757** | 7,308 | 7,305 |
| RS-03 | 64 | 8 | 2 GiB | 3,638 | 7,589 | 7,578 |
| RS-04 | 64 | 8 | 8 GiB | 3,686 | 7,837 | 7,835 |
| RS-05 | 256 | 24 | 2 GiB | 3,608 | 5,008 | 4,961 |
| RS-06 | 256 | 24 | 8 GiB | 3,671 | 4,976 | 4,974 |
| RS-07 | 256 | 8 | 2 GiB | 3,498 | 6,630 | 6,616 |
| RS-08 | 256 | 8 | 8 GiB | 3,490 | 5,546 | 5,545 |
| RS-09 | 1,024 | 24 | 2 GiB | 3,276 | 4,704 | 4,665 |
| RS-10 | 1,024 | 24 | 8 GiB | 3,251 | 4,933 | 4,929 |
| RS-11 | 1,024 | 8 | 2 GiB | 3,093 | 6,602 | 6,591 |
| RS-12 | 1,024 | 8 | 8 GiB | 3,083 | 7,217 | 7,215 |

Idle baseline (10 s, nothing of ours running): 7 requests queued, 1 flush (`jbd2`).

## Findings
- FACT: identity passed 12 of 12, `dirty` false. `snc-restate`, `resp_bench` and `restate-server` sha256 are the same
  in all 12 and equal to TB-1 (`r640-dc1-tb1`) and one of TB-ID's two `snc-restate` builds; Restate 1.8.1, Rust 1.97.0,
  SDK 0.13.0.
- FACT: every screen ended with 8,192 operations in flight (all 8 x 1,024 slots), as a closed loop should. By Little's
  law each operation waited about 8,192 / 3,500 = 2.3 s, so the screens say nothing about latency at the 1 ms SLO.
- FACT: the 1M accounts took 113 to 127 s per configuration; the blktrace sample fell inside that phase, as designed.
- FACT: every server log has 1,895 to 28,642 `Invocation error, retrying` warnings (`h2 pool connection error` to the
  SDK at 19080), all after `HTTP ingress shutdown requested`, none before. They come from teardown, not from the
  measured window.
- INF: flush or FUA requests in the samples are 4,704 to 7,837 against 1 idle, and more than 99% come from `jbd2`.
  On ext4 an `fdatasync` of a file that grew commits the journal, and the commit's flush is issued by `jbd2`, so this is
  what a RocksDB WAL synced on every write looks like. Per-process counts cannot prove that Restate's own syncs caused
  them; the default periodic commit (5 s) alone would give about 2. The blktrace gate (`CRITERIA.md`, R640 identity
  check) is met for all 12.
- INF: the top six (RS-01..RS-06) lie within 4% (3,608 to 3,757) on one 30 s screen each; there is no repeat, so their
  order inside that band is not shown to be stable. More connections per thread lowered throughput (64 > 256 > 1,024).

## Post-freeze qualification record (Codex: keep the failed jobs distinct)
`qualify.yml` re-ran all 36 configurations on each PR that touched `bench/restate/**` or `bench/postgres/**`. A job
passes only if (`bench/durability/dlw.py`) all 20 positive marks pass, every non-void negative control is rejected, at
least 5 of 20 (a quarter) are rejected, and the load exits 0, which it does only if it drains within its bound. A
FAILED job is never counted as a pass. No failed job was re-run.

| Run | PR, head | Failed job | Positive marks | Negative controls | Load | Cause of FAILED |
|---|---|---|---|---|---|---|
| 47416159548 | #222, 367caa0b | RS-05 | 19 of 20 (m9, `seen_bad 6`) | 20 rejected | drained, rc 0 | positive mark m9 |
| 47416159548 | #222, 367caa0b | RS-11 | 20 of 20 | 14 rejected, 6 void | drained no, rc 1 | load did not drain |
| 47417434769 | #222, ba7773af | RS-12 | 20 of 20 | 1 rejected, 19 void | drained no, rc 1 | load did not drain, and 1 < 5 rejected |
| 47444324147 | #227, 5d773b2a | RS-09 | 20 of 20 | 16 rejected, 4 void | drained no, rc 1 | load did not drain |
| 47444873720 | #227, e5f71b87 (merged head) | RS-12 | 20 of 20 | 16 rejected, 4 void | drained no, rc 1 | load did not drain |

FACT (each job's log: resp_bench `drained no` and the summary's `"rc": 1`): every other job in these four runs passed,
RS-02 in all four. Only RS-05 has failed a positive mark. RS-09, RS-11 and RS-12 FAILED because the load did not drain
within its 10 s bound on the 4-vCPU VM (RS-12 in run 47417434769 also had too few rejected controls); they are not
selected and nothing here relies on them.

**Correction (2026-12-05, Codex review of #231).** This section first said RS-09, RS-11 and RS-12 failed on void
negative controls. That was wrong: 14 and 16 rejected controls with no control passing meet the control rule, and
only RS-12 in 47417434769 fell short of it. The error came from reading the counts in each job's summary line without
its `"rc": 1` field (the load's exit status) and without checking the pass rule in `dlw.py`; an earlier note that
1,024-connection configurations overload the VM was taken as the cause. No result or status changes.

## What goes forward under the frozen procedure
- The best screen counts for B2 (`CRITERIA.md`, tuning budget): **RS-02** (3,757 ops/s), qualified
  (`qualification/RS-02.json`). Codex accepted this selection under the frozen procedure; it says nothing about B2
  settlement-SLO compliance (`docs/handoff/TRACK_B_TBS1_Codex_Review.md`). Its lead over RS-01 is 1.6%, no repeats.
- RS-05 stays unqualified for any counted run (`RS05_QUALIFICATION_NOTE.md`); it was screened only. It is not the best
  screen, so the choice does not depend on it.
- Low-rate rule: every screen is above 2,500 ops/s, but a screen is closed-loop throughput with no SLO. TB-1 measured
  about 25 ms Restate latency against a 1 ms reply deadline (`TB1_RESULT.md`), so the SLO-bound capacity may still be
  "below 2,500". That is decided at B2 by the frozen low-rate rule, not by these screens. UNRESOLVED.
- Open for Codex: a screen counts debit acknowledgements, while B2 decides on full settlement.

## Deviations (none changes the numbers above)
1. Step 6 killed its own shell (exit 144) before copying or pushing: `pgrep -af '[b]lktrace'` matched the word
   "blktrace" in the same block's commit message, and `pkill` killed the shell. The R640 session finished step 6 as
   written from a script file outside the checkout. The runner had already exited 0; the evidence was complete on disk.
2. The lab user's `sudo` asked for a password; cody refreshed it at steps 1b, 2, 4 and 6. FACT: no password or secret
   is in the pushed files (searched for passw, secret, token and private keys).
3. Step 2's `apt-get install blktrace` pulled recommended packages (ffmpeg, GTK). INF: no effect: no service started,
   and the hashed binaries, the pinned packages and `identity.py` are unchanged. Whether any shared library that the
   hashed binaries load was upgraded is not recorded; TB-S2 step 1 now prints recent `dpkg` upgrades.
4. Step 3 piped `build.sh` through `tail`, which hides its exit status. FACT: no effect: the binaries' hashes equal
   TB-1's.
5. Step 1b set the governor and `numa_balancing` (the card stops unless they read 72 performance and 0), but the output
   is not in the evidence. TB-S2 rev 2 keeps it in `host.txt`.

The fixed pattern for later cards is in `docs/r640/README.md` (root, process checks, as written) and in
`docs/r640/TB_SCREEN_OUTBOX.md` rev 2.
