# AFR-D-02 D02-3: K2 watermark, gates 1 and 2 (branch only)

Status: gate 1 (build) done on a branch, 2026-12-23. Gate 2 (offline correctness) is **not passed**: Codex and Duet
both held it at 666ee10a with two FM-6 counterexamples (a misdirected watermark write that only partly lands in a
segment lost the newest flush silently; a watermark image inside a valid record refused an intact log). Both are
reproduced at 666ee10a and answered at 2c446f03. Codex then held 2c446f03 on UNRESOLVED 7 of that head (a torn,
never acknowledged flush whose payload held a sector naming the end refused: a crash-only refusal, design B9); it
is answered by the per-file key below. Gate 2 stays open until Codex and Duet re-review. Not merged; no R640 run.
Authority: cody's "Yes," (docs/handoff/D02_K2_Gates_Owner_Decision.md). Design: docs/AFR_001_D02_CRASH_DESIGN.md
section 4.

## What was built (both engines, same bytes)

- `wal/sNNN/watermark`: 8 KiB, two 4 KiB slots alternating by generation. A slot is eight copies of one 512-byte
  sector: magic `SNCWMRK1`, format 2, stream, CRC32C of the sector, generation, space UUID, LSN `W`, and a 16-byte
  key drawn at random when the file is made and kept on every rewrite. The key is never sent anywhere. A slot reads
  as valid only if all eight sectors are valid and equal, so a torn watermark write falls back to the older slot.
- Write path: watermark(k) is submitted only after data(k) completes; one watermark write in flight, later
  completions coalesce; `durable_lsn` (every acknowledgement and every outside report of the durable end) moves only
  when the watermark write completes. C++ overlaps data(k+1) with watermark(k); Rust is synchronous.
- Recovery refuses when `W` is at or above the first LSN the log does not hold ("acknowledged WAL records missing
  from LSN e (watermark W)"), when the file is missing or damaged beside segments, and when a valid watermark
  sector of this stream and space, under the file's key, naming an LSN at or above the segment's end sits in that
  segment at or after
  where the walk stopped (FM-6, any one 512-byte sector of the write is enough). Sectors inside valid records are
  payload and never count. Without a segment the file is made again (a crash inside its creation is a crash
  alone). Before serving, the start raises `W` to the recovered end.
- `wal_sync=none` keeps no watermark promise and checks none.

## Gate 2 results

| Case | C++ | Rust |
|---|---|---|
| U-a: damage inside the newest acknowledged flush | refuses (T39) | refuses (`damage_inside_the_last_flush_window...`) |
| U-b: newest flush lost or zeroed to the end | refuses (T30) | refuses (`the_watermark_refuses...`) |
| FM-6: the newest watermark write lands on its own flush, one 512-byte sector of it (Codex's partial-slot case) | refuses (T39) | refuses (`the_watermark_refuses...`) |
| FM-6: a whole watermark image past the end of the log (nothing acknowledged overwritten) | recovers | recovers |
| A valid record whose payload holds a watermark image naming a later LSN (Codex's false refusal) | recovers (T39) | recovers (`watermark_images_in_payloads_and_torn_tails`) |
| A torn, never acknowledged flush holding an image of the acknowledged end | crash tail (T39) | crash tail |
| The same torn flush, only its first block on disk, holding a sector under the file's key naming the end (a misdirected write) | refuses (T39) | refuses |
| The same, under any other key (bytes a client could choose; Codex's crash-only case at 2c446f03) | crash tail (T39) | crash tail |
| The same, a sector of another space | crash tail (T39) | crash tail |
| FM-6: a flush's data written over a watermark slot instead of its segment | refuses: the other slot names the flush (T39) | refuses |
| FM-7: lost newest segment (lost directory entry) | refuses (T39, a rolled multi-segment log) | refuses |
| FM-7: lost watermark file beside segments | refuses | refuses |
| Both watermark slots damaged | refuses | refuses |
| Never-acknowledged torn flush (watermark below it) | crash tail, no refusal (T29, T30, T33, T5/T6) | crash tail (`a_torn_last_flush...`, 480+ trials) |
| Cross-engine: lost newest flush in the other engine's space | C++ refuses Rust's | Rust refuses C++'s |

Mutants, each caught: C++ 6 of 6 (watermark never advances; recovery check removed, caught only by the message
since the start's own `W > end` check still refuses; FM-6 search removed; missing accepted; damaged accepted;
acknowledgement before the watermark write, caught by `test_wal_write_cap` and T39). Rust 5 of 5 (the first five).
After Codex's HOLD at 666ee10a, each engine also catches: the search starting at the segment start instead of the
walk's stop; `>` for `>=` against the end; a whole 4 KiB slot required instead of one sector; the key not compared;
the space not compared (Duet F-1 at 2c446f03); an all-zero key (Duet H-2 at c04b198e: two fresh files must get
different non-zero keys); a new key at each start (Duet H-3 at dd106819: after a restart and one more commit the key
is unchanged, and that first watermark write, misdirected onto its own flush while the file keeps the pre-restart
slots, refuses; this case alone catches the mutant) (C++ 7 of 7, Rust 7 of 7).

C++ overlap (`test_watermark_overlap`, `--wrap=sri_write` holding every watermark completion): flushes 2 and 3
complete while watermark(1) is held, no second watermark write is issued, `durable_lsn` stays 0; releasing it moves
`durable_lsn` to 1 and issues one coalesced write naming 3; releasing that moves it to 3. Mutants caught 3 of 3: a
second watermark write while one is in flight; the pending LSN not advanced by later flushes; `durable_lsn` taken
from the pending flush instead of the completed write.

Random probe (`experiments/afr_d02_k2_probe/k2_probe.rs`, Rust core, dev VM, exploratory): one account and eight
acknowledged deposits, each its own flush; then one byte flipped in the newest flush (U-a) or the segment zeroed from
a random point in one of the eight flushes to its end (U-b); 600 trials each.

| Build | U-a: refused / intact / silent loss | U-b: refused / intact / silent loss |
|---|---|---|
| main f07da313 (control) | 0 / 0 / **600** | 0 / 69 / **531** |
| K2 branch | 600 / 0 / **0** | 531 / 69 / **0** |

"Intact" means the zeroing began past the newest record (padding only) and every deposit came back. The control
reproduces the residual every time it is hit; K2 refuses every such case and never refuses an intact log.

## UNRESOLVED or not covered

1. **Upgrade.** A format-2 space written by main has segments and no watermark, so this build refuses it. Merging
   needs a decision: a format bump with a one-time adopt step, or accept a missing watermark once (which leaves that
   start without U-a/U-b cover). Format change: cody's call.
2. **Slot contents differ from design section 4.** The slot has no term or CRC of record `W` and no truncation
   binding. They matter for truncation and reseed lowering (section 4, step 2.7), which neither engine has today
   (no runtime WAL truncation; a seed starts a new directory). Needed before any truncation lands.
3. **Cost.** One more synced 4 KiB write per flush. Not measured; gate 3 (R640) is not authorized.
4. **Recovery read cost.** The FM-6 search adds a 512-byte-stride pass from each segment's end of log to the end of
   the file (on a clean log, the unwritten tail of the newest segment); not measured
   (the frame search alone cost about 8% of restart on 26 full segments, bench/results/d02-restart-search-devvm-20261223).
5. **Rust ordering.** Closed in part: `each_acknowledged_end_is_on_the_watermark_before_the_ack` checks, after
   each of 200 commits, that the watermark on disk names exactly `durable_lsn` (a watermark lagging one record is
   caught). Rust's writer is synchronous, so a reorder inside `flush` that still writes the watermark before return
   is not observable by a test; C++ has the completion-order test (`test_wal_write_cap`).
6. **Outside the one-fault budget:** a lost watermark write together with lost data; a rollback of a whole stream
   directory; a misdirected watermark write that lands on another file leaves `W` behind (no loss by itself, but the
   newest flush loses cover until the next write).
7. **The key is the only thing that tells a misdirected write from client bytes.** A client would need the key, which
   is only in the watermark file and in sectors on disk. Anyone who can read the node's disk can forge a refusal
   (fail closed, no loss); a 128-bit guess succeeds with probability 2^-128.
8. **Placement.** The search covers any sector of a misdirected watermark write that lands in a WAL segment of its
   own stream, whatever the extent layout, because each sector identifies itself. A sector landing in another
   stream's segment is not searched there: it overwrote nothing this stream acknowledged, and that stream's own `W`
   refuses the damage to its log. Landing in a non-WAL file is that file's own damage check, not this one's.
