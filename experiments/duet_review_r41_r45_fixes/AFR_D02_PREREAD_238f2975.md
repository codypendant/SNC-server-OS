# Duet pre-read: AFR-D-02 / AFR-R-01 silent loss on WAL damage, on main 238f2975 (2026-12-22)
Asked to get ready for Fable's AFR-D-02 design. No design PR or branch exists yet (open PRs: #550, #551, #552).
RelWithDebInfo, 4 vCPU, snc_server rebuilt at 238f2975.

## Reproduction (RAN): probes/afr_d02/walloss.py
One node, one shard, lease authority on a local witness, --checkpoint-s 3600 (so recovery reads the WAL). One
account created, then 20 deposits of 1 cent, each acknowledged (durability=DURABLE, RWF_DSYNC). SIGKILL. Damage the
newest WAL segment, restart with the same flags, read the balance. Two runs each, identical results:
| Damage | Restart | Acknowledged deposits missing | Message |
|---|---|---|---|
| none (control) | runs | 0 | none |
| one bit flipped in deposit 10's record (mid-file) | runs | **11** (deposit 10 and all 10 after it) | **none** |
| deposit 10's 4 KiB block zeroed (mid-file) | runs | **11** | **none** |
| one bit flipped in the last record | runs | 1 | none |
STATUS after the flipped restart reports nothing either (role, term, shards, live, degraded, blocked, epoch, leases).
CONFIRMED: G-14(a) and (b) are both still violated as the register says (AFR-R-01 DEFECT; G-14 "(a) VIOLATED,
(b) ABSENT"). Acknowledged writes vanish with exit 0 and no operator-visible sign.

## Why (READ, src/core/storage.cpp SegmentWalk::next_group, scan_stream)
- A record that fails its check ends the walk of that segment as a torn tail (`torn_ = true; break`). Nothing looks
  past it, so valid records with the next LSNs after it are dropped. In the newest segment no "WAL gap" check runs.
- A whole zero 4 KiB block at a block boundary is taken as "the unwritten rest of the segment" and also ends the
  walk, without setting torn.
- engine.cpp only adds torn_tails to a counter; no refusal, and no log line on the start we ran.

## What this means for the design (INFERRED, to attack it with)
1. Two different gaps:
   - CORRECTED 2026-12-22 06:50 UTC (our first wording here was too strong): a later valid record proves damage
     only if it belongs to a later flush, and the v1 format does not mark flush boundaries. Without a format
     change the only bound is the one the Rust core uses (C4: cap a flush at 2 MiB, refuse a valid record more than
     2 MiB past the damage). That would catch damage older than the last flush window, which C++ does not check
     today: RAN, 700 acknowledged 1-cent deposits, one bit flipped about 2.7 MiB before the end, C++ restarted
     silently with 696 missing (probes/afr_d02/walloss.py, N=700 HIT=5). It would NOT catch our 20-deposit rows
     (all within the last ~80 KiB); the Rust core pins the same residual as U-1
     (rust/tests/recovery.rs damage_inside_the_last_flush_window_reads_as_a_torn_tail, ran: passes).
   - Damage to the last flush, or loss of whole newest flushes (our flip_last row, zeroed tail, rolled-back
     superblock) leaves nothing to detect. That is the part only a durable acknowledged boundary (AFR-D-02 option a,
     or c) can close, as the register says; framing alone (b) cannot.
2. A design should be checked against all four rows above plus: zeroed tail blocks, an older-segment hit
   (AFR-R-24), an unknown record type (AFR-R-02), multi-shard, and a standby promoted from such a WAL.
3. The owner rule from 2026-11-16 still binds: performance cannot weaken G-14(b); limits 10% throughput, 10% p99.

## Fable's "biggest guarantee still open" claim
The register marks three rulings critical and DEFECT: AFR-R-01 (this), AFR-R-10 (async standby auto-promoted) and
AFR-R-21 (unauthenticated ports; much of the TLS work has landed since). We did not check whether the R-10 and R-21
cells are current. AFR-R-01 is the only critical durability defect for synchronous or single-node setups. Plausible;
not verified as "the" top item.
