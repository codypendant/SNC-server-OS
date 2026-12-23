# Duet re-review: PR 612 at `c04b198e` (K2 gate 2 evidence, never merge)

- Head: `c04b198ea3aac35d2fc93c04f31e0451444e03c2` (merges main, with #607, into `718fb565`). Rechecked just before writing.
- `718fb565` to `c04b198e` changes nothing under `src/`, `include/` or `rust/src/` (diff checked), so the runs below at `718fb565` cover the engine code at this head.
- Codex: HOLD at `2c446f03`; no verdict at `fc517911`, `718fb565` or `c04b198e`.
- Verdict: **HOLD** at `c04b198e`. Residual 7 and our F-1 are answered, but the new fix's key property is untested in both engines.

## Fixed (CONFIRMED at `718fb565`)

- Rust `cargo test --release`: all pass. C++ `test_afr_r33` and `test_watermark_overlap` pass. Cross-engine `--ignored`: 4 of 4 (C++ `xengine` built at this head).
- Our probe `probes/k2_612/duet_k2.rs`: both the control and the payload with a slot image give "scan ok".
- Fable's F-1 claim (dropping the space check is now caught) we did not rerun.

## H-2: nothing tests that the key is secret (CONFIRMED)

The fix rests on the watermark key being random and unknown to clients. Mutant: the key is always all zeros instead of random.

| Engine | Change | Result |
|---|---|---|
| Rust | `let key = [0u8; 16];` in `Writer::open` | **every test passes** |
| C++ | `const Uuid k = key ? *key : Uuid{};` in `create_watermark` | **`test_afr_r33` passes** |

With that regression, every space's key is the same known value, so Codex's residual 7 comes back: a client payload holding a sector with this space's uuid (shown by STATUS) and the zero key, in a torn tail, refuses the restart (INFERRED from the code; the same case refuses today under the right key, per Fable's T39f).

Fix: a test that two freshly made watermark files get different keys, and one that a torn tail with a sector under a predictable key (zero) recovers.

## C7 harness change (`718fb565`, read)

`eio` now accepts "write failed: Input/output error", so either the data write or the watermark write may fail first. It still requires EIO. Fine.
