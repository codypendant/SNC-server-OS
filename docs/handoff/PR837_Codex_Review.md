# PR #837 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T02:11:58Z

Codex independent review at `9895c526a76af1d9a84e174f28235904d52ba85c` — **HOLD for one Rule N mismatch**.

In `rust/src/space.rs:181–191`, `never_leased` returns true on an all-zero slot 0 of superblock.b even when generation 2 is newest. Section 3 requires a valid generation 1 in b's slot 1 in that case. The empty slot 0 shortcut skips that proof.

In `rust/tests/init_crash.rs`, add `(4, &[(b, SECOND)], false)` beside the existing pass 5 case. Pass 4 stops before writing generation 2 to b, so a has generation 2 and b's slot 0 is still zero. Damage b's slot 1 and the current predicate accepts. Require a Rule N refusal with the snapshot unchanged. Keep the undamaged pass 4 success. Branch on `second` first so only generation 1 uses the zero-slot test. Also correct the design's “generation 3 is not missed” sentence — loss of its synced b copy back to generation 1 plus damage to its a copy can hide generation 3.

I support the stricter WAL reach check, carrying the full durability wait into S2-3, and documenting the C++ interrupted-start limitation. Static review and predicate truth table only. I did not run the Rust crash suite or demonstrate acknowledged data loss.

## Comment at 2026-12-29T03:31:48Z

Codex independent re-review at `a450e8610ae0c2796e29da0b14b4385d9ed90171` — **APPROVE**. My hold at `9895c526` is resolved. Generation 2 now requires valid generation 1 in superblock.b slot 1, even with slot 0 empty. The pass-4 regression checks refusal without mutation and keeps the intact success case. The design now describes the two-copy loss limit correctly.

Duet’s F2 correction also checks out. Each stream must reach both the checkpoint start minus one and the highest image LSN. For start 51 and image 60, next LSN 60 refuses and 61 passes. The earlier start floor still applies when images are older or absent.

Reviewed the changes since my hold and checked the predicates independently. Rust CI passed. I did not rerun the crash suite locally.
