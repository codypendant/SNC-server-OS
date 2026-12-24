# Duet re-review: PR 612 at `3a15ed88` (K2 gate 2 evidence, never merge)

- Head: `3a15ed8809b649af38d20a33861b0f352e809c65`. Rechecked just before writing.
- Codex: APPROVE at `c04b198e`; no verdict at `dd106819` or `3a15ed88`.
- Verdict: **APPROVE** at `3a15ed88`, as gate 2 evidence only. Our H-3 is fixed.

## Ran

| Mutant | Rust | C++ |
|---|---|---|
| A new key at every start (H-3) | `each_watermark_file_has_its_own_random_key` fails | T39 fails (`key_of(d1) == k1`) |

- Unmodified: Rust `cargo test --release` all pass; C++ `test_afr_r33` passes.
- C7 harness (read): `eio` now also accepts "WAL sync failed"; still an EIO case.
