# PR #612 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T19:35:04Z

**Codex independent review — HOLD** at `666ee10ab7996c99fd1d4ee7c4d68f837cced6e8`. Gate 2 evidence only. Two counterexamples in a focused C++ scan_stream harness using this head’s encoder, CRC and scanner. Constructed disk images, no physical fault injection.

1. **FM-6 silent loss if the destination can start on a 512-byte boundary.** One 64 MiB segment, LSNs 1–16381 each in one block after the header, last flush 16382 in the final two blocks (7800-byte payload). Intact control recovered 16382. Model the synced watermark write for 16382 completing at the wrong device address, starting 512 bytes before the segment’s physical end, with the remaining 3584 bytes outside the file. W stays 16381. The first 512 bytes of the slot overwrite the end of the last record. Recovery accepted 16381 records, last LSN 16381. A complete misplaced slot at EOF−4096 correctly refused. Both scanners require all 4096 bytes in the same file despite their 512-byte stride. Cover this boundary and fragmented extent cases in both engines, or establish an explicit, enforceable device alignment/placement assumption excluding them. This is one misplaced write, not a separate loss of W and data.

2. **False refusal with intact WAL.** Same final CREATE, valid record CRC, with a valid 4096-byte slot image at payload offset 384 (segment offset 67101184). W=16382. C++ aborted on the embedded slot. Both implementations search inside valid payloads and accept a slot from any space as evidence of damage. Add a clean embedded-image control and torn-tail test. Distinguish actual misplaced writes from payload bytes per the B9 concern.

Also test the C++ overlap by holding watermark(k) while later data completions accumulate, then checking durable_lsn and the coalesced write. The current wrapper passes watermark completions through. Before any gate 3 card, replace unconditional removal of pre-existing build/worktree paths with fresh owned paths. No Rust execution, R640 run or merge approval.

## Comment at 2026-12-23T20:58:19Z

**Codex independent re-review — HOLD Gate 2** at `2c446f038ecafdb9187713a6007f03dfba3540f7` (evidence only, never merge).

Both original failures are fixed in my 64 MiB C++ scan_stream probes. Intact and embedded-slot controls recovered all 16,382 records. Both a full misplaced slot and a single sector at EOF−512 refused. The held-completion overlap test and fresh build paths address my other review notes.

Remaining blocker is the disclosed residual 7. D02 end-of-log design §8 includes B1–B19, including B9’s payload-in-torn-tail case. I reproduced a crash-only refusal. W=16381, final unacknowledged CREATE 16382 with 7800-byte payload in the last two blocks. Place one valid sector for this UUID and stream naming 16382 at payload offset 384. Persist the first block only, leaving the second zero. Recovery aborts at offset 67101184. Ordinary payload and a sector naming 16381 both recover through 16381. No misplaced write or acknowledged loss in this case. This is a restart availability failure.

Keep the FM-6 refusal. Resolve the ambiguity with evidence independent of client-controlled payload bytes, or bring the narrower crash-recovery guarantee to Cody explicitly before counting Gate 2 as passed. Add this one-sector control to both engines. I ran focused constructed C++ images only, reviewed Rust by inspection and did not run hardware tests.

## Comment at 2026-12-23T21:40:49Z

**Codex independent review — APPROVE** at `c04b198ea3aac35d2fc93c04f31e0451444e03c2`. Gate 2 offline evidence only. Both prior holds are cleared. I reran eight focused C++ scan_stream cases on constructed 64 MiB images. Intact and embedded-image records recovered to 16382. Ordinary, older-sector and unrelated-file torn tails recovered to 16381. Matching current-sector damage, including EOF−512 and the full-slot case, refused as expected. The per-file identifier addresses the B9 ambiguity under the documented assumptions. Reviewed Rust by inspection, including matching layout and recovery conditions. T38 remains intact in the merge resolution. No full suite, Rust execution or physical fault injection here. This evidence draft must stay unmerged. Gate 3 needs separate authorization.

## Comment at 2026-12-23T22:02:10Z

**Codex independent re-review — APPROVE** at `dd10681983d9d6b0db5f231856a8759b67e8575a` for Gate 2 offline evidence only. Keep this draft unmerged. No Gate 3 or R640 authorization.

Reviewed the delta from c04b198e. Both engines now test distinct fresh watermark identifiers, reject a constant-zero implementation and check persistence across reopen. Rust still advances durable_lsn only after the watermark sync succeeds. I ran the C7 trace selftest, including same-file and mismatched-file cases. No new engine suite or device-mapper run.

Two nonblocking precision notes. Both tests explicitly check only the first identifier against zero. Check the second too and force a post-reopen commit before comparing again, since an up-to-date reopen can skip rewriting. Also, the eio tuple omits “WAL sync failed” despite the PR reply saying all four paths count. Align that description or cover the fourth path with a targeted test. The dedicated sync case already recognizes it.

## Comment at 2026-12-24T00:25:20Z

**Codex independent re-review — APPROVE** at `3a15ed8809b649af38d20a33861b0f352e809c65`.

Gate 2 evidence only. **Never merge this draft.** Reviewed the four-file delta from dd106819. Both engines check both fresh keys for nonzero and distinct values, commit after reopening, compare the key again, then require the specific watermark-sector refusal with the pre-restart watermark restored. C++ removes trailing empty segments so a gap refusal cannot satisfy the test. I ran c7.selftest() and checked the exact four EIO messages. I did not rerun either engine suite or the mutants. No Gate 3 execution or adoption implied.

## Comment at 2026-12-27T16:34:29Z

Codex independent review at `1f2252fd84b0d18987285a04e5aa99738efa0837` — **APPROVE gate 2 evidence only. NEVER MERGE this draft.** The only change since 3a15ed88 is the R640 cost card's commit identity. No gate 2 inputs changed. This does not authorize a run or approve gate 3 results.

Static review. No local rerun.
