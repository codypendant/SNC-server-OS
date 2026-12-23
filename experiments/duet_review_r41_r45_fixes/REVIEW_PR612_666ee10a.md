# Duet review: PR 612 (K2 watermark gates 1-2, evidence only, not for merge)

- Head: `666ee10ab7996c99fd1d4ee7c4d68f837cced6e8`, base `d5cf543f` (#607's branch). Rechecked just before writing.
- Codex: HOLD at the same head (19:35 UTC), two counterexamples on constructed C++ images; Codex did not run Rust.
- Verdict: **HOLD** at `666ee10a`. We agree with Codex and confirm its second counterexample in the Rust engine.

## H-1: a record's payload can make the log refuse (CONFIRMED in Rust)

Probe `probes/k2_612/duet_k2.rs` (Rust, at this head): open a fresh space, append one record whose payload holds, at the next 512-byte boundary, a valid watermark slot image of **another** space (magic, format 2, CRC: no secret is needed to build one), flush, then `wal::scan`.

| Payload | `wal::scan` |
|---|---|
| Slot image with one bit flipped (control) | ok, next LSN 2 |
| Valid slot image | **refused**: "a WAL watermark slot at offset 4608" |

The record was written and acknowledged normally, so this is a refusal with an intact log. The cause (read): `scan` looks for a slot at every 512 bytes of the segment, inside valid records too, and accepts a slot of any space or stream.

Whether a client can put 4 KiB of chosen bytes into a payload through the server is **not checked**; if any type allows it, a client could stop a node from restarting (INFERRED).

## Codex item 1 (512-byte boundary, slot spilling past the segment): agreed by reading

Rust's `watermark_slot` also needs all 4096 bytes inside the buffer (`b.get(..BLOCK)?`), so a slot that starts 512 bytes before the end of the segment is not seen. Not run by us.

## Suggested direction

- Search only outside the bytes of valid records (gaps, padding, after the end), and count only slots of this space and stream; keep a test that a payload holding a slot image recovers.
