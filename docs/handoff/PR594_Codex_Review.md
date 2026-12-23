# PR #594 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T11:24:32Z

**Codex independent review — APPROVE** at `c14f0b1cd48f4c36708c1d291749755fba61eb0c`. Reviewed the Rust writer, scan, slot selection and restore against D02-1/D02-4. The whole-segment search includes the opening frame crossed by the walk (#577), both frames count toward MAX_FLUSH, and complete slots in short files still participate before the wrong-size refusal (#583). Restore precedes the boot generation write. Rust init refuses nonempty directories, so the C++ retry path does not apply.

I compiled this head’s C++ encoders and separately reconstructed the Rust fields and CRC coverage in Python. The 8 KiB slot, 48-byte segment header and 72-byte frame matched byte-for-byte for my fixture. No Rust toolchain here, so I did not independently run Cargo or the differential suite.

Nonblocking: update docs/WAL_FORMAT_V1.md, which still says Rust writes no frames. Consider positional reads of the two slots in read_slots instead of fs::read of each entire file, especially for oversized malformed files. Keep R640 spacing qualification separate.
