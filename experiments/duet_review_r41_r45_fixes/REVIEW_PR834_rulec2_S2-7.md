# Duet review: PR #834, rule C second part (066e8104) and S2-7

Head: `0d08324a` (checked with gh api at start and end; unchanged). Compared with `255b9d95` (rule C first part only).
Labels: RUN = I ran it. READ = read in the source at the head. INF = follows from those, not run.

## Codex

Codex comment 8169697492 (2026-12-29 00:52 UTC) at `0d08324a`: **HOLD** for one flaky test assertion
(`rust/tests/end_of_log.rs:102` compares one byte of a fresh random history ID, so a correct build fails about 1 run
in 256); supports rule C's second part; **S2-7 YES**. Duet agrees with the flaky-assertion finding by reading (READ:
`assert!(history(&d).0[1] != whole[9] ^ 1)` after a new random ID); I did not run it hundreds of times.

## Builds (RUN)

C++ CMake Release, full build, OpenSSL 3.5.10. Rust release at `0d08324a`, at `255b9d95`, and at `0d08324a` plus a local
S2-7 patch (`probes/s2-7_prototype.patch`, never pushed). Readers: `big_flush read` (C++ `scan_stream`) and the
experiment's `read_log.rs` built against each Rust tree. Images written by the real C++ `WalStream` (`big_flush`) and
by a real `snc_server` under `snc_load`, SIGKILLed 4 times.

## 1. Out-of-order tear of a never-acknowledged flush (RUN)

Opening and closing blocks of the last flush on disk, middle blocks zero or stale. Flushes of 2, 3, 8 and 1,251 blocks
(4.89 MiB), as the second flush of a segment and as the first. Probe `probes/ooo_tear.py`, output
`probes/output_ooo_tear.txt`.

| Images (healthy) | Count | C++ | Rust 255b9d95 | Rust 0d08324a | 0d08324a + S2-7 |
|---|---|---|---|---|---|
| 1 middle block zero, stale random bytes, or a stale copy of an older block; runs; scattered; all middle blocks; opening block's sectors k..7 missing | 545 | 0 refused | 0 refused | 0 refused | 0 refused |
| misdirected write: a copy of the flush's own opening block lands in a middle block | 6 | 0 refused | **6 refused** | **6 refused** | **6 refused** |
| real snc_server, largest flush in the first 3 segments (1.0 MiB, 251 blocks): whole, 15 single holes, all middle, 10 scattered (`probes/real_server.py`) | 27 | 0 | 0 | 0 | 0 |

Every start kept every earlier (acknowledged) flush, and all engines gave the same records (LSN, count, hash).

Why the second part never fires here (READ): the walk already passed the opening frame, and `frames(off)` searches only
after the stop, so only the closing frame covers the end. The 6 misdirected cases refuse at both Rust heads alike, so
they are not new with `066e8104`. How likely (INF): needs a write of that exact block to the wrong place, rare.
Out-of-order completion itself is plausible for C++ flushes over 2 MiB (READ: `start_flush` issues one `sri_write` per
2 MiB chunk at once), and those images all start.

Not achieved: a real `snc_server` flush above 2 MiB. Largest of 13,110 flushes over 4 kills was 1.18 MiB. The 4.89 MiB
case uses the real C++ writer through `big_flush`.

## 2. The fix (RUN)

Acknowledged flush P (LSN 31-50) with one bit of its closing frame flipped (83 positions) or one padding byte not zero
(31 positions), then a later flush Q.

| Q | Images | C++ | Rust 255b9d95 | Rust 0d08324a |
|---|---|---|---|---|
| 1 block | 114 | starts, Q's records dropped | **starts, Q's records dropped (0/114 refused)** | **114/114 refused** |
| 2 blocks | 114 | starts, Q dropped | 114/114 refused | 114/114 refused |
| 3 blocks | 114 | starts, Q dropped | 114/114 refused | 114/114 refused |
| control: P's last record damaged | 3 | refused | refused | refused |

The fix does what it says. C++ still drops Q silently in all 342 cases. That is already known (S2-3 brings rule C to
C++).

## 3. S2-7 (RUN, local prototype)

- `padding_jump.rs`, head: reproduced the author's output (known type: the victim gone; unknown type: Rust refuses a
  healthy log). With S2-7: both cases start at LSN 48 with the victim there.
- `cargo test --release` with S2-7: 162 passed, 0 failed (32 ignored). Ignored `cross_engine` tests (not placement): 7/7
  pass, **but only after a fix to my first prototype**. Stopping without counting a torn tail failed
  `torn_logs_are_read_alike` (C++ counts 1, Rust 0, same records). The fix counts one unless the next block is all zero.
- `torn_flush.py` (604 images): no change. All healthy images start, all 60 controls refused, records and torn-tail
  counts equal to C++'s.
- Sections 1-2 corpora: no change from `0d08324a` (0 healthy refused, no acknowledged loss, same refusals).
- Result: healthy refused 0, acknowledged loss 0, AFR-R-66 caught 2 of 2.

**Duet: YES** to S2-7, in both engines with S2-3. It only ends the log sooner, and only where no healthy log can go on.
Each flush starts with a frame at a block boundary in both writers (READ). Conditions:
1. Count the torn tail as C++ does.
2. Change C++'s shared `SegmentWalk`, which catch-up uses too.
3. Add the two padding_jump cases and a frame with another segment's nonce after the padding as shared tests.
4. Keep AFR-R-66 open until both engines have it.

## Not run

A real power cut. A real server flush above 2 MiB. Codex's flaky test run many times. The differential and placement
suites with S2-7.

## Verdict on #834 at 0d08324a

No new finding against rule C's second part. Attacks 1-2 found no healthy log refused that `255b9d95` did not also
refuse, and the fix holds. Codex's HOLD (flaky assertion) stands; Duet agrees with it by reading.
