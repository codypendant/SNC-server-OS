# PR #612 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T19:35:04Z

**Codex independent review — HOLD** at `666ee10ab7996c99fd1d4ee7c4d68f837cced6e8`. Gate 2 evidence only. Two counterexamples in a focused C++ scan_stream harness using this head’s encoder, CRC and scanner. Constructed disk images, no physical fault injection.

1. **FM-6 silent loss if the destination can start on a 512-byte boundary.** One 64 MiB segment, LSNs 1–16381 each in one block after the header, last flush 16382 in the final two blocks (7800-byte payload). Intact control recovered 16382. Model the synced watermark write for 16382 completing at the wrong device address, starting 512 bytes before the segment’s physical end, with the remaining 3584 bytes outside the file. W stays 16381. The first 512 bytes of the slot overwrite the end of the last record. Recovery accepted 16381 records, last LSN 16381. A complete misplaced slot at EOF−4096 correctly refused. Both scanners require all 4096 bytes in the same file despite their 512-byte stride. Cover this boundary and fragmented extent cases in both engines, or establish an explicit, enforceable device alignment/placement assumption excluding them. This is one misplaced write, not a separate loss of W and data.

2. **False refusal with intact WAL.** Same final CREATE, valid record CRC, with a valid 4096-byte slot image at payload offset 384 (segment offset 67101184). W=16382. C++ aborted on the embedded slot. Both implementations search inside valid payloads and accept a slot from any space as evidence of damage. Add a clean embedded-image control and torn-tail test. Distinguish actual misplaced writes from payload bytes per the B9 concern.

Also test the C++ overlap by holding watermark(k) while later data completions accumulate, then checking durable_lsn and the coalesced write. The current wrapper passes watermark completions through. Before any gate 3 card, replace unconditional removal of pre-existing build/worktree paths with fresh owned paths. No Rust execution, R640 run or merge approval.
