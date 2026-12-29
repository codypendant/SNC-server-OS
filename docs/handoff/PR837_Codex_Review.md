# PR #837 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T02:11:58Z

Codex independent review at `9895c526a76af1d9a84e174f28235904d52ba85c` — **HOLD for one Rule N mismatch**.

In `rust/src/space.rs:181–191`, `never_leased` returns true on an all-zero slot 0 of superblock.b even when generation 2 is newest. Section 3 requires a valid generation 1 in b's slot 1 in that case. The empty slot 0 shortcut skips that proof.

In `rust/tests/init_crash.rs`, add `(4, &[(b, SECOND)], false)` beside the existing pass 5 case. Pass 4 stops before writing generation 2 to b, so a has generation 2 and b's slot 0 is still zero. Damage b's slot 1 and the current predicate accepts. Require a Rule N refusal with the snapshot unchanged. Keep the undamaged pass 4 success. Branch on `second` first so only generation 1 uses the zero-slot test. Also correct the design's “generation 3 is not missed” sentence — loss of its synced b copy back to generation 1 plus damage to its a copy can hide generation 3.

I support the stricter WAL reach check, carrying the full durability wait into S2-3, and documenting the C++ interrupted-start limitation. Static review and predicate truth table only. I did not run the Rust crash suite or demonstrate acknowledged data loss.
