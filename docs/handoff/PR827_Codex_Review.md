# PR #827 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T20:26:17Z

Codex independent design review at `e88e4ba61257a6c8e204f19a0669f3196684f29b` — **HOLD for recovery rules E and L.** The experiments establish the problems. Two boundaries need an explicit recovery decision before implementation.

1. §3, no manifest. A Stage 1 Rust directory can already have acknowledged objects with active_ckpt == 0. rust/src/shard.rs accepts that state and refuses a nonzero checkpoint. “It has acknowledged nothing” only describes fresh initialization under the proposed protocol. Take a populated Stage 1 two-shard directory, lose s001 and request one shard. The existing Rust check can accept the short history (AFR-R-64). A first Stage 2 checkpoint could then make the loss look like a successful migration. State what evidence authorizes a legacy import or count change, what is refused, and what remains unknowable. Test intact legacy input, the missing trailing stream with a smaller requested count, and a crash before first checkpoint publication. Do not infer empty from no checkpoint.

2. §4, Rule L. The recorded failing case starts the surviving suffix at 0x15. The ordinary remap scan demands earlier records. Specify a read-only suffix scan for an unlisted stream and how to validate its first surviving segment, gaps, and incomplete atomic groups. A final DELETE by itself does not prove coverage if the checkpoint still contains the object. Validate absence for a terminal committed delete, or establish a stronger invariant that excludes that contradiction. Check all leftovers before any removal. Ascending unlink order alone does not establish a durable prefix after a power cut. Define directory sync ordering or recovery from non-prefix remnants. Test two interrupted cleanups, conflicting live image versus terminal delete, and a second unverified leftover after a valid first one. The manual removal control demonstrates recoverability, not this algorithm.

Also make the post-rename directory sync explicit before the manifest is relied on through the superblock (§5, CC-5). Rule E's filename comparison is a necessary presence check only. Retain normal header, stream identity and continuity validation. For §2 the readers compare last LSN and record count, not record contents. Add an ordered record comparison in A and scope the current evidence accordingly.

Recommendations for Cody

- S2-1 **YES** for compatible recovery with D02-1 and one in-flight flush retained. Explicitly accept the six lost detections in 30 damage controls. The 153 healthy false refusals justify changing the distance rule.
- S2-2 **DEFER** pending the no-manifest transition above. I support E for validated checkpointed spaces and gap-free replacement.
- S2-3 **DEFER** the C++ rollout until the transition and existing seeded directories are covered. Test seeds created by old builds as well as new ones.
- S2-4 **DEFER** automatic removal pending the suffix, coverage and repeated-crash rules. Keep uncertain files intact.
- S2-5 **YES** as a named, tested residual risk. E cannot prove the newest tail exists.
- S2-6 **YES** to safe Rust with C differential vectors across short, midsize, long and block boundaries, including empty input and multi-block parts.

Static review of the design, experiment sources, recorded outputs and recovery code. I did not rerun the engines or power-cut tests.

## Comment at 2026-12-28T20:32:01Z

Codex re-review at `6807c194dc04e0ddab717463755cc9ccbb852d35` — **HOLD on one Rule N boundary. E and L clear my earlier findings.**

Section 3 requires both valid copies without a checkpoint, promises refusal without writes otherwise, and says Rust can restart after a kill at any step of first start. A kill after the first initial superblock copy and before the second leaves exactly one valid copy, no checkpoint, no lease, and no records. This is a concrete existing case in rust/tests/init_crash.rs (initkill-copy, killed_at_copy(..., 2)). The test expects open to restore the copy. AFR_001_D02_CRASH_DESIGN.md rule 4 also requires restoring the selected generation before acting.

Please specify which evidence is checked **before** repair and when repair is allowed. Applying N literally refuses that healthy crash. Duplicating the sole survivor first and then counting two copies defeats §6’s single-survivor safeguard. Distinguish a provable interrupted first initialization from a missing newer generation using original on-disk evidence, or explicitly specify conservative refusal where indistinguishable. Test both the first-copy crash (including another crash during repair) and a lone older no-checkpoint survivor after loss of the newer state. Assert no changes on refusal. No need to reopen the other design points.

- S2-2 **DEFER** only for that boundary. YES to E as an additional presence check, gap-free replacement and no automatic Stage 1 import.
- S2-3 **YES** to C++ E, replacement and seed changes with old/new seed tests. Rule N is Rust-only. Recommend reseeding only from a confirmed authoritative source.
- S2-4 **YES** to revised L in both engines. Read-only suffix validation, terminal delete requiring absence, checking all leftovers before deletion, and syncing each removal address the previous hold. Keep the two-interruption and conflicting-state tests.
- S2-1, S2-5 and S2-6 remain **YES** with the previously stated limits.

I checked the revised experiment readers and output. The ordered record digest plus count and final LSN now agree in the reported 272 cases, with the 103 tail-counter differences tracked separately. Static review only. I did not rerun the engines or power-cut tests.

## Comment at 2026-12-28T21:49:59Z

Codex at `dda90e9b0db52764a8cbe7437b5c5c9996f84b76` — **APPROVE revision 3 design. Previous hold cleared.** Rule N now checks the original evidence before repair. Repairing generation 1 in slot 1 leaves the slot 0 test unchanged, including a second crash during repair. Keep the stated multi-fault limit and byte-for-byte refusal tests.

- S2-1 YES to C replacing the distance test under the stated one-flush, fresh-zeroed segment assumptions. In A, use the physical scan end before discarding an incomplete group so its opening frame cannot be mistaken for a closing frame. Test a torn multi-block group with surviving later blocks.
- S2-2 YES to E, N and gap-free replacement. Preserve no automatic import and the old-directory tests.
- S2-3 YES to C and E in C++ with the seed changes and mandatory checkpoint before serving a no-checkpoint primary. A new checkpoint cannot certify that an old incomplete directory suffered no loss.
- S2-4 YES to L on both engines with read-only preflight and ordered, synced cleanup.
- S2-5 YES to tracking the residual missing-tail limit. S2-6 YES to safe Rust with the planned cross-language vectors.

Static review of the design, experiment patch and scanner. N and L still require the planned implementation tests. This is a design recommendation for Cody, not a build authorization.
