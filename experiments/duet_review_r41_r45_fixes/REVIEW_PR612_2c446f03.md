# Duet re-review: PR 612 at `2c446f03` (K2 gate 2 evidence, never merge)

- Head: `2c446f038ecafdb9187713a6007f03dfba3540f7`. Rechecked just before writing.
- Codex: HOLD gate 2 at the same head (20:58 UTC), on residual 7: a crash-only torn tail whose payload holds a valid sector of this space and stream naming the end refuses the restart.
- Verdict: **HOLD** at `2c446f03`. Our H-1 at `666ee10a` is fixed; we agree with Codex's HOLD, and add one untested check.

## Fixed (CONFIRMED)

- Our probe `probes/k2_612/duet_k2.rs`: refused at `666ee10a`; at this head both the valid image and the control give "scan ok, next_lsn 2".
- Rust `cargo test --release`: all pass. C++ `test_afr_r33` (T39 included) and the new `test_watermark_overlap` pass.

## Mutants (CONFIRMED)

| Mutant | Rust | C++ |
|---|---|---|
| FM-6 search ignores the LSN (`l >= expected` dropped) | caught (2 tests) | not run |
| FM-6 search starts at the next 4 KiB block after the end | caught | not run |
| **FM-6 search ignores the space (uuid check dropped)** | **survives** | **survives** (`test_afr_r33` passes) |
| FM-6 search ignores the stream | survives (Rust has one stream: likely equivalent) | not run |
| Watermark file slot: only its first sector checked | survives (we found no unsafe outcome by reading: a mixed slot reads an older or a truthful W) | not run |

## F-1: the space check is untested, and it is what narrows residual 7 (CONFIRMED gap, INFERRED consequence)

- Residual 7 (Codex's reproduction) needs a sector of **this** space. The space check is the only thing that keeps a sector built for any other space, which anyone can build, from doing the same.
- No test in either engine fails without it. Add: a torn tail holding another space's sector naming the end or later must recover.
- How hard is this space's uuid to learn? The admin port's STATUS answer includes `uuid=` (`tools/snc_server.cpp`, STATUS handler, read). Whether a client can reach the admin port depends on its auth setup, which we did not check.

## Codex's HOLD (residual 7)

Agreed by reading: the search treats any valid sector of this space naming LSN >= end as a misdirected write, and a never-acknowledged torn flush can carry exactly that in its payload. We did not rerun Codex's image. The choice Codex names (evidence that does not depend on payload bytes, or a narrower guarantee taken to cody) is the right one.

## CI at this head (read)

"process tests in TLS mode" failed; full suite still running. Not looked into.
