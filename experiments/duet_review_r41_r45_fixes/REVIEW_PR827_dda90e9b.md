# Duet review: PR 827, Rust Stage 2 design, revision 3

- **Head reviewed:** `dda90e9b`, rechecked with `gh api` at the start and at the end. Base `dd1da74c`. Since `6807c194`, only
  the doc, the register row, the owner record and the experiment files changed. There is no engine code.
- **Codex:** APPROVE at `dda90e9b` (comment 8165409172). S2-1 to S2-6 are YES. Codex's review was static. It notes that
  slice A must use the physical scan end before it discards an incomplete group, and must test a torn multi-block group.
- **Duet verdict: APPROVE.** Both of Duet's HOLD points at `6807c194` are answered. Rule C held against everything I ran
  (counts below). The findings below are corrections and test requests. None of them blocks the design.

## Answers

| # | Duet | Reason |
|---|---|---|
| S2-1 | **Yes**: rule C replaces the 2 MiB check | RUN. Rule C refused 0 of 12,398 healthy torn logs (including a real C++ flush of 18.25 MiB). It refused 216 of 222 damage controls. The 6 it missed are the doc's two stated limits, one of each kind on each of 3 logs. Slice A should add the 3 tests in finding 2. |
| S2-2 | **Yes** to E, N and the gap-free replacement | N is unchanged from what I read, and N is still not run as code. Its proof is now read before the repair. One row of its table that I ran (p6) holds. |
| S2-3 | **Yes** | As at `6807c194`, plus the checkpoint taken at a start that finds none. Tests with older seeds before the C++ PR merges. |
| S2-4 | **Yes** to rule L in both engines | No change from my earlier answer. L is not run as code. |
| S2-5 | **Yes** | |
| S2-6 | **Yes** (READ only) | |

## Rule C as I implemented it (`probes/rulec_check.py`)

**Rule C, exactly as the patch does it.** Find the first frame at or after the walk's end that has this segment's nonce and
covers `expected`. If any byte from the block after that frame to the end of the file is not zero, refuse. D02-1 still
runs.

**My checker.** A Python reader:
- Its walk follows `wal.rs::scan`.
- Its frame matcher is the one from Duet's `p1`.
- It also computes check K and today's 2 MiB check, so the three can be compared.

**Cross-checks.** On the author's 604 `torn_flush.py` images, the checker gives the same verdict as the author's
committed table for C, K and the 2 MiB check, in every row. On every image where both ran, it agrees with `read_log` built
with `closing_frame.patch` (RustC).

## Ran (Release C++, Rust release, -j2, OpenSSL 3.5.10; counts are refuse/accept and what was expected)

1. **The author's `torn_flush.py`** (readers: C++, RustC, my C, K and 2 MiB check):
   - Matches `output_torn_flush.txt` exactly.
   - Healthy: C refused 0 of 484. K refused 158 of 180 healthy images with forged payloads.
   - Damage: C refused 120 of 120. C++ accepted 72 of them, short.
2. **Every-block sweep, `big_flush` 4.89 MiB flush (T), plain and forged payloads.** For every one of T's 1,251 blocks: cut off
   from that block; that block missing; every block before it missing. That is 7,506 images.
   - C++ and RustC refused 0.
   - My C checker, on the quarter of the images it ran on, refused 0.
   - K refused 624 of the 938 forged images it ran on.
   - Tears at 512-byte steps around both frames of T: 80 plain and 80 forged images. RustC and C refused 0. K refused 31
     of the 80 forged ones.
3. **A real C++ flush.** `p1`, made to run with disk noise, gave a flush of 19,132,304 bytes (18.25 MiB, LSN 85266 to 160000)
   behind an acknowledged flush of 13.2 MiB. On it:
   - **Sweep, every 4th block:** 3,504 images. C++ and RustC refused 0; my C checker refused 0 of the 219 it ran.
   - **Sector tears near the frames:** 130 images, refused 0.
   - **Duet's p2 categories (seed 827):** 122 healthy images, all accepted by C++, RustC and my C.
   - **p2 controls:** C refused 60 of 60. C++ started short in 38.
   - **Note:** Duet's 15.7 MiB log was not kept. These 122 images come from the new flush with the same generator. This
     is not a rerun of Duet's exact images.
4. **Two streams, real server** (`p5`): 2 shards, SIGKILL during pipelined creates, 6 runs. Per stream:
   - as killed: 12 of 12 accepted;
   - 480 tears of the last flush: 0 refused;
   - 24 damage controls: 24 refused.

   The flushes were small (0.07 to 0.21 MiB), and only my C checker was used.
5. **Attacks** (`p_attacks_*.txt`; each case was run on the small log and on the real one, with the same results):
   - **A valid record with LSN equal to the closing frame's last LSN, that plus 1, `e`, `e+1` or 2^30:**
     - inside the torn hole: C accepts, as it should. K refuses LSNs above the last.
     - behind T's closing block: C refuses, which is right, because no honest writer puts bytes there. C++ accepts.
   - **Damage that C catches and K misses:** the acknowledged flush P is damaged and T left only a 32-byte fragment. C
     refuses; K and C++ accept short.
   - **Damage that K catches and C misses:** P's last block (its tail records and closing frame) and T's frames are gone,
     with T's records intact. C, C++ and today's no-window reader accept short. K refuses, because it anchors on P's
     opening frame.
   - **Nothing of T on disk:** everything accepts short. This is the stated limit.
   - **Zero-filled or truncated tail:** accepted.
   - **`spare.tmp`:** C ignores it. Rust today refuses a spare that holds a header or data, while C++ accepts one whose
     header names the next LSN. That is the slice C work ("adopting a named one"), not rule C.
   - **Reused segment** (stale bytes behind T): with T torn, C refuses. This fails closed.
6. **Rule N, one row** (`p6`, C++ first start killed before its 1st, 2nd and 3rd write-open of `superblock.b`):
   - At the second, `superblock.a` slot 0 holds generation 0 **with a lease**, and `superblock.b` slot 0 is zero.
   - So the row "C++ directory whose first start was cut short: not zero, or a lease, refuses" holds, through the lease.
7. **AFR-R-65**, tallied from Duet's `p4`:
   - Decreases: 104 states. 62 refuse all three counts, 74 at least one.
   - Increase 2 to 4: 15 of 32 refuse the old count.
   - 89 states refuse at least one count. 0 acknowledged accounts are lost.
   - The doc and the register row say 62, 89 and 15 of 32, and their windows match the p4 steps. Accurate. The doc does
     not give the denominator 104, which is not an error.

## Findings

1. **Rule C is what the doc says (RUN).**
   - 0 refusals in 12,398 healthy images. RustC read all of them except the 492 of `p5`, which only my
     checker read.
   - 216 of 222 damage controls refused.
   - Every damage case is found except the doc's stated limit: the closing frame is gone too, or nothing of a later flush
     is on disk.
2. **Tests for slice A** (from the runs above):
   - (a) The case in which K finds damage and C does not: P's closing block and T's frames gone, T's records intact. It is
     a stated limit, so the test should pin the verdict.
   - (b) A non-zero byte behind T's closing block on an otherwise healthy log must refuse.
   - (c) The reused or pre-written segment refusal. Rule C assumes the tail is zero. Any later change that recycles
     segments, or a filesystem that returns stale data from unwritten extents, turns into false refusals. These fail
     closed. Section 3's "a later design that reuses them must repeat the no-sync control" should also name rule C.
3. **A correction to Duet's own record.** At `6807c194` I wrote that "K misses only damage that also destroys the closing
   frame". In fact K also anchors on the opening frame, so it catches one case that C misses (finding 2a). The doc's
   statement of C's limit is right.
4. **Rule N (READ).**
   - The proof is now read before the repair, and the repair writes only slot 1. This answers Codex's boundary. Codex
     agrees.
   - p6 confirms that C++'s first write is generation 0 in slot 0, with a lease.
   - The table's other rows depend on code that does not exist yet (slice B).
5. **S1-2 in the owner record.**
   - "Duet said yes to 18 and left out `config.mint_local` without a reason" matches Duet's committed answers. I searched
     the Duet branch: no reason was ever recorded.
   - "Codex and the author recommended all 19" matches the Codex column.
   - The claim that the split was put to cody rests on "the coordinator's account (20:47 UTC)" of a chat post. That account
     is not in Git, and it was given 40 minutes after cody's 20:06:55 answer. It is labelled as secondhand, so it does not
     misstate anything. I cannot verify it.

## Read

- the diff since `6807c194`; `closing_frame.patch`;
- C++ `SegmentWalk`, `refuse_lost_flushes`, `start_flush`, `open_segment`, `take_spare` and the preparer, the
  `WalStream` start (`unlink` and a new segment), `append_raw` (the same flush path), and the first start's superblock
  writes;
- Rust `scan`, `new_segment` and `segments`;
- the Codex comments.

## Run vs inferred

- **RUN:** every count above.
- **READ:** the three premises of rule C:
  - one flush in flight (C++ `inflight_`; Rust asserts it);
  - block-aligned flushes;
  - new zero segments, never rewound (`seg_off_` is reset only on a new segment).

  Also READ: the standby uses the same flush path.
- **INF:** that the premises hold under power loss. It was not run.

## Not run

- power loss or `dm-log-writes`
- atomic groups, cut or torn (Rust today refuses groups; Codex's test)
- rules N and L as code
- standby `append_raw` logs
- 4 or more streams
- the R640

Probes are in `probes/`. All work directories were deleted.
